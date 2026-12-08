use nsh_core::element::{Component, NoEvent, Registry, Root, Scope, desktop};
use nsh_core::platform::Idiom;
use nsh_core::prelude::{Appearance, IntoElement, idiom, os};

pub mod about;
pub mod app;
pub mod client;
pub mod command_data;
pub mod connection_state;
pub mod converter_draft;
pub mod converter_options;
pub mod desktop_nav;
pub mod domain_store;
pub mod draft;
pub mod layout;
pub mod locale;
pub mod model;
pub mod page_data;
pub mod pages;
pub mod product_copy;
pub mod proxy_groups;
pub mod query;
pub mod ui;
pub mod yaml_highlight;
pub mod yaml_summary;

pub const CAPABILITIES_JSON: &str = r#"{
  "application": true,
  "windows": true,
  "clipboard": true,
  "statusBar": true,
  "openUrl": {
    "schemes": ["https", "http", "clash"]
  },
  "host": ["core.*", "platform.*"]
}"#;

pub const MAIN_WINDOW_JSON: &str = r#"{
  "title": "Paws",
  "titleBar": {
    "style": "hidden",
    "height": 48
  }
}"#;

pub struct WindowedAppRoot;

impl Component for WindowedAppRoot {
    type Props = ();
    type Event = NoEvent;

    fn view(_: (), _: Scope<Self::Event>) -> impl IntoElement {
        if os().is_desktop() && idiom() != Idiom::Terminal {
            desktop::window()
                .id("main")
                .title("Paws")
                .content(|| app::PawsApp::element(app::PawsAppProps::default()))
                .into_element()
        } else {
            app::PawsApp::element(app::PawsAppProps::default()).into_element()
        }
    }
}

pub fn ui_sets() -> Vec<Registry> {
    Vec::new()
}

pub fn root() -> Root {
    Root::of::<WindowedAppRoot>()
        .app_id("com.richerfu.paws")
        .appearance(Appearance::System)
        .tokens(ui::tokens::paws_tokens())
        .capabilities_json(CAPABILITIES_JSON)
        .main_window_json(MAIN_WINDOW_JSON)
}
