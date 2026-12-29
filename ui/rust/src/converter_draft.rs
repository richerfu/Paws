use nsh_core::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::client::CoreClient;
use crate::draft::DraftEdits;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct CustomParam {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct ConverterDraft {
    #[serde(default)]
    pub advanced: bool,
    #[serde(default)]
    pub source_sub_url: String,
    #[serde(default)]
    pub client_type: String,
    #[serde(default)]
    pub backend: String,
    #[serde(default)]
    pub remote_config: String,
    #[serde(default)]
    pub exclude_remarks: String,
    #[serde(default)]
    pub include_remarks: String,
    #[serde(default)]
    pub filename: String,
    #[serde(default)]
    pub emoji: bool,
    #[serde(default)]
    pub node_list: bool,
    #[serde(default)]
    pub sort: bool,
    #[serde(default)]
    pub udp: bool,
    #[serde(default)]
    pub need_udp: bool,
    #[serde(default)]
    pub tfo: bool,
    #[serde(default)]
    pub scv: bool,
    #[serde(default)]
    pub fdn: bool,
    #[serde(default)]
    pub expand: bool,
    #[serde(default)]
    pub append_type: bool,
    #[serde(default)]
    pub insert: bool,
    #[serde(default)]
    pub new_name: bool,
    #[serde(default)]
    pub surge_doh: bool,
    #[serde(default)]
    pub clash_doh: bool,
    #[serde(default)]
    pub custom_params: Vec<CustomParam>,
    #[serde(default)]
    pub short_url_api: String,
    #[serde(default)]
    pub config_upload_api: String,
}

#[derive(Clone)]
pub struct ConverterDraftState {
    pub draft: Signal<Option<ConverterDraft>>,
    pub dirty: Signal<bool>,
    pub loading: Signal<bool>,
    pub initialized: Signal<bool>,
    pub load_error: Signal<String>,
    edits: Signal<DraftEdits>,
    client: CoreClient,
}

impl ConverterDraftState {
    pub fn new(client: CoreClient) -> Self {
        Self {
            draft: signal(None),
            dirty: signal(false),
            loading: signal(false),
            initialized: signal(false),
            load_error: signal(String::new()),
            edits: signal(DraftEdits::new()),
            client,
        }
    }

    pub fn update(&self, mutate: impl FnOnce(&mut ConverterDraft)) {
        let Some(mut current) = self.draft.get_untracked() else {
            return;
        };
        mutate(&mut current);
        let mut edits = self.edits.get_untracked();
        edits.edit();
        batch(|| {
            self.edits.set(edits);
            self.draft.set(Some(current));
            self.dirty.set(true);
        });
    }

    pub async fn load(&self, owner: Owner) {
        if self.loading.get_untracked() {
            return;
        }
        let ticket = self.edits.get_untracked().ticket();
        batch(|| {
            self.loading.set(true);
            self.load_error.set(String::new());
        });
        let res = self.client.send("converter.loadDraft", json!({})).await;
        if !owner.is_live() {
            return;
        }
        let unchanged = self.edits.get_untracked().unchanged_since(ticket);
        batch(|| {
            self.loading.set(false);
            match res {
                Ok(val) => match serde_json::from_value::<ConverterDraft>(val) {
                    Ok(d) if unchanged => {
                        self.draft.set(Some(d));
                        self.initialized.set(true);
                        self.dirty.set(false);
                        self.load_error.set(String::new());
                    }
                    Ok(_) => {}
                    Err(e) => {
                        self.load_error
                            .set(format!("Invalid response payload: {e}"));
                    }
                },
                Err(err) => {
                    self.load_error.set(err);
                }
            }
        });
    }

    pub async fn parse(&self, owner: Owner, input: &str, changed_msg: String) {
        let ticket = self.edits.get_untracked().ticket();
        let value: Option<ConverterDraft> = self
            .client
            .run_typed("converter.parseUrl", json!({ "input": input }), None)
            .await;
        if !owner.is_live() {
            return;
        }
        let Some(d) = value else {
            return;
        };
        if !self.edits.get_untracked().unchanged_since(ticket) {
            self.client.push_error(changed_msg);
            return;
        }
        let mut edits = self.edits.get_untracked();
        edits.edit();
        batch(|| {
            self.edits.set(edits);
            self.draft.set(Some(d));
            self.initialized.set(true);
            self.dirty.set(true);
        });
    }

    pub async fn save(&self, owner: Owner, saved_notice: String) {
        let Some(draft) = self.draft.get_untracked() else {
            return;
        };
        let ticket = self.edits.get_untracked().ticket();
        let ok = self
            .client
            .run_raw(
                "converter.saveDraft",
                json!({ "draft": draft }),
                Some(saved_notice),
            )
            .await;
        if owner.is_live() && ok.is_some() && self.edits.get_untracked().unchanged_since(ticket) {
            self.dirty.set(false);
        }
    }
}
