//! Writing to the drawing that leaves everything or nothing.
use std::collections::BTreeSet;

use ocs_plugin_api::drawing::{DrawingChange, DrawingObject, OP_DRAWING_WRITE, write_drawing};
use ocs_plugin_api::host::{HostApi, TableOperation};
use ocs_plugin_api::ops::{OpItem, OpItemOutcome, OpRequest, OpUndo, OpUndoMode};

use crate::read::Reader;

/// Items of one request. The program takes 4,096 and 64 MiB of them, and one may have 64 KiB.
const ITEMS: usize = 500;
const LABEL: &str = "Nest";

/// A change that the program would not make.
#[derive(Debug, PartialEq)]
pub struct Refused {
    pub index: usize,
    pub code: String,
    pub message: String,
}

/// What of `changes` the program would refuse. Nothing is changed: a request is applied whole or not at all, and each
/// one here ends with an item that is always refused. The layers have to come first.
pub fn would_refuse(host: &mut dyn HostApi, changes: &[DrawingChange]) -> Result<Vec<Refused>, String> {
    let split = changes.iter().take_while(|change| matches!(change, DrawingChange::Layer(_))).count();
    let (layers, objects) = changes.split_at(split);
    let mut refused = Vec::new();
    for (number, some) in objects.chunks(ITEMS).enumerate() {
        let never = DrawingChange::Erase("0".into());
        let mut items = Vec::with_capacity(layers.len() + some.len() + 1);
        for change in layers.iter().chain(some).chain([&never]) {
            let mut change = change.clone();
            if let DrawingChange::Create(DrawingObject { shape: Some(shape), .. }) = &mut change {
                // The rest of a long one is points like these.
                shape.keep_points(0, shape.points_at_once());
            }
            let args_json = serde_json::to_string(&change).map_err(|e| e.to_string())?;
            items.push(OpItem { item_id: items.len() as u32, args_json });
        }
        let mut request = OpRequest::new(1, OP_DRAWING_WRITE, 0, String::new());
        request.items = items;
        request.undo = Some(OpUndo { label: LABEL.into(), mode: OpUndoMode::Auto });
        let answer = host.op_invoke(&request)?;
        let mut found = Vec::new();
        let mut refused_last = None;
        for (index, result) in answer.results.iter().enumerate() {
            let OpItemOutcome::Rejected { code, message, .. } = &result.outcome else {
                return Err("the program applied a change that it was to refuse".into());
            };
            if index == layers.len() + some.len() {
                refused_last = Some((code.as_str(), message));
            } else if code != "NotApplied" && (index >= layers.len() || number == 0) {
                let index = if index < layers.len() { index } else { index + number * ITEMS };
                found.push(Refused { index, code: code.clone(), message: message.clone() });
            }
        }
        match refused_last {
            Some(("UnknownHandle" | "InvalidHandle", _)) => refused.append(&mut found),
            // Not this item, but the whole request.
            Some((_, message)) => return Err(message.clone()),
            None => return Err("the program gave no answer".into()),
        }
    }
    Ok(refused)
}

/// Makes the changes as one step for UNDO and gives the handle of each, or leaves the drawing as it was. `before` has
/// the handles of model space, `layers` the names of the layers.
pub fn write(
    host: &mut dyn HostApi,
    changes: Vec<DrawingChange>,
    before: &BTreeSet<&str>,
    layers: &BTreeSet<String>,
) -> Result<Vec<Option<String>>, String> {
    let long = |change: &DrawingChange| match change {
        DrawingChange::Create(DrawingObject { shape: Some(shape), .. }) => {
            shape.point_count().is_some_and(|count| count > shape.points_at_once())
        }
        _ => false,
    };
    if changes.len() <= ITEMS && !changes.iter().any(long) {
        // One request, and the program applies that whole or not at all.
        return write_drawing(host, LABEL, changes);
    }
    // write_drawing would open and close a group of its own around several requests, and leave the first ones when a
    // later one is refused. So each call here is one request, all of them in this group.
    host.begin_undo_group(LABEL);
    let written = in_parts(host, changes).map_err(|error| match take_back(host, before, layers) {
        Ok(()) => format!("{error}. Nothing of it is left in the drawing"),
        Err(left) => format!("{error}. A part of it is still in the drawing ({left}). Use UNDO first"),
    });
    host.end_undo_group();
    written
}

fn in_parts(host: &mut dyn HostApi, changes: Vec<DrawingChange>) -> Result<Vec<Option<String>>, String> {
    let mut handles = Vec::with_capacity(changes.len());
    let mut changes = changes.into_iter().peekable();
    while changes.peek().is_some() {
        let mut some: Vec<DrawingChange> = changes.by_ref().take(ITEMS).collect();
        let mut tails = Vec::new();
        for (index, change) in some.iter_mut().enumerate() {
            if let DrawingChange::Create(DrawingObject { shape: Some(shape), .. }) = change {
                tails.extend(shape.split("")?.into_iter().map(|tail| (index, tail)));
            }
        }
        let new = write_drawing(host, LABEL, some)?;
        for (index, tail) in &mut tails {
            if let (DrawingChange::AppendPoints { handle, .. }, Some(Some(new))) = (tail, new.get(*index)) {
                handle.clone_from(new);
            }
        }
        let tails: Vec<DrawingChange> = tails.into_iter().map(|(_, tail)| tail).collect();
        for tails in tails.chunks(ITEMS) {
            write_drawing(host, LABEL, tails.to_vec())?;
        }
        handles.extend(new);
    }
    Ok(handles)
}

/// Erases what is new in the drawing, in the undo group that is open.
fn take_back(host: &mut dyn HostApi, before: &BTreeSet<&str>, layers: &BTreeSet<String>) -> Result<(), String> {
    let mut reader = Reader::new(host);
    let now = reader.model_space()?;
    let now_layers = reader.layers()?;
    let new = now.into_iter().filter_map(|object| object.handle).filter(|handle| !before.contains(handle.as_str()));
    let erase: Vec<DrawingChange> = new.map(DrawingChange::Erase).collect();
    for some in erase.chunks(ITEMS) {
        write_drawing(host, LABEL, some.to_vec())?;
    }
    for layer in now_layers.into_iter().filter(|layer| !layers.contains(&layer.name)) {
        host.table_operation(TableOperation::LayerDelete { name: layer.name, erase_objects: false })?;
    }
    Ok(())
}
