/// Product geometry in logical points. Device identity never follows width.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorkspaceLayout {
    pub sidebar: bool,
    pub can_expand: bool,
    pub expanded: bool,
    pub sidebar_width: f32,
    pub inset: f32,
    pub gap: f32,
    pub content: f32,
    pub usable: f32,
    pub master_detail: bool,
    pub collection: f32,
    pub collection_min: f32,
    pub detail_min: f32,
    pub overview: bool,
    pub connection: f32,
    pub table_details: bool,
}

pub fn workspace_layout(
    width: f32,
    desktop: bool,
    expanded_preference: Option<bool>,
    scale: f32,
    page_max: f32,
) -> WorkspaceLayout {
    let sidebar = desktop || width >= 840.0;
    // Even an explicitly expanded sidebar must leave a useful single pane.
    let can_expand = sidebar && width >= 800.0;
    let expanded = can_expand && expanded_preference.unwrap_or(width >= 1100.0);
    let sidebar_width = if sidebar {
        if expanded { 232.0 } else { 64.0 }
    } else {
        0.0
    };
    let inset = if sidebar { 20.0 } else { 16.0 };
    let content = (width - sidebar_width).max(0.0);
    let bounded_content = if page_max.is_finite() {
        content.min(page_max)
    } else {
        content
    };
    let usable = (bounded_content - inset * 2.0).max(0.0);
    let gap = if sidebar {
        if usable >= 640.0 { 16.0 } else { 8.0 }
    } else {
        12.0
    };
    let text_scale = scale.max(1.0);
    let collection_min = 240.0 * text_scale;
    let detail_min = 320.0 * text_scale;
    let master_detail = sidebar && usable >= collection_min + gap + detail_min;
    let collection = (usable * 0.36)
        .min(340.0 * text_scale)
        .min(usable - gap - detail_min)
        .max(collection_min);
    let overview = sidebar && usable >= 300.0 * text_scale + gap + detail_min;
    let connection = (usable * 0.39)
        .floor()
        .min(360.0 * text_scale)
        .min(usable - gap - detail_min)
        .max(300.0 * text_scale);
    WorkspaceLayout {
        sidebar,
        can_expand,
        expanded,
        sidebar_width,
        inset,
        gap,
        content,
        usable,
        master_detail,
        collection,
        collection_min,
        detail_min,
        overview,
        connection,
        table_details: usable >= 800.0 * text_scale,
    }
}

impl WorkspaceLayout {
    /// On a split view the requested inspector must leave a usable collection.
    pub fn inspector_width(self, preferred: f32) -> f32 {
        preferred
            .max(self.detail_min)
            .min(self.usable - self.gap - self.collection_min)
    }
}
