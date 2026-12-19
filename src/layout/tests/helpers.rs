//! Helpers shared by the layout tests.

use super::*;

pub fn add_window(id: usize) -> Op {
    Op::AddWindow {
        params: TestWindowParams::new(id),
    }
}

pub fn focused_id(layout: &Layout<TestWindow>) -> Option<usize> {
    layout.focus().map(|win| *win.id())
}

/// Ids of the windows in each column of the scrolling space, in order.
pub fn columns_of(space: &Workspace<TestWindow>) -> Vec<Vec<usize>> {
    space
        .scrolling()
        .columns()
        .map(|col| col.tiles().map(|(tile, _)| *tile.window().id()).collect())
        .collect()
}

pub fn drawer_columns(layout: &Layout<TestWindow>) -> Vec<Vec<usize>> {
    columns_of(layout.drawer().space())
}

/// The output that `Op::AddOutput(output_id)` added.
pub fn output(layout: &Layout<TestWindow>, output_id: usize) -> Output {
    let name = format!("output{output_id}");
    layout.outputs().find(|o| o.name() == name).unwrap().clone()
}

pub fn output_window_ids(layout: &Layout<TestWindow>, output_id: usize) -> Vec<usize> {
    let output = output(layout, output_id);
    layout
        .windows_for_output(&output)
        .map(|win| *win.id())
        .collect()
}
