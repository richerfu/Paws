use nsh_core::prelude::*;

pub mod activity;
pub mod converter;
pub mod logs;
pub mod overview;
pub mod profile_editor;
pub mod profiles;
pub mod proxies;
pub mod resources;
pub mod settings;
pub mod tools;

pub fn placeholder_page(label: &str) -> AnyElement {
    view().flex_1().child(text(label.to_owned())).into_element()
}
