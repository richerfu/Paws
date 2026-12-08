use std::f32::consts::TAU;

use nsh_core::canvas::{LineCap, LineJoin};
use nsh_core::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IconName {
    Info,
    House,
    LayoutDashboard,
    Rss,
    Activity,
    Settings,
    Power,
    ShieldCheck,
    GitBranch,
    Network,
    Plus,
    RefreshCw,
    ChevronRight,
    ChevronDown,
    ChevronUp,
    ArrowLeft,
    EllipsisVertical,
    Ellipsis,
    Check,
    Circle,
    CircleCheck,
    X,
    Download,
    FilePenLine,
    Trash2,
    History,
    Palette,
    Archive,
    Database,
    ScrollText,
    Unplug,
    Stethoscope,
    PawPrint,
    Clock,
    QrCode,
    Search,
    Zap,
    TriangleAlert,
    ArrowUp,
    ArrowDown,
    Square,
    Play,
    LoaderCircle,
    FolderTree,
    Github,
    ExternalLink,
    FileText,
    FileUp,
    Eye,
    EyeOff,
    Save,
    RotateCcw,
    ListFilter,
    ScanQrCode,
    PanelLeft,
    Globe,
    Layers,
    SlidersHorizontal,
    Copy,
    Link,
    Pause,
    Stop,
}

fn round_rect(
    p: Painter,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    fill: bool,
    stroke: bool,
) -> Painter {
    let p = p
        .begin_path()
        .round_rect(bounds(point(px(x), px(y)), size(px(w), px(h))), px(r));
    if fill {
        if stroke { p.fill().stroke() } else { p.fill() }
    } else if stroke {
        p.stroke()
    } else {
        p
    }
}

fn circle(p: Painter, cx: f32, cy: f32, r: f32, fill: bool, stroke: bool) -> Painter {
    let p = p.begin_path().arc(cx, cy, r, 0.0f32, TAU).close_path();
    if fill {
        if stroke { p.fill().stroke() } else { p.fill() }
    } else if stroke {
        p.stroke()
    } else {
        p
    }
}

fn ellipse_path(cx: f32, cy: f32, rx: f32, ry: f32) -> String {
    format!(
        "M {} {} A {} {} 0 1 0 {} {} A {} {} 0 1 0 {} {} Z",
        cx - rx,
        cy,
        rx,
        ry,
        cx + rx,
        cy,
        rx,
        ry,
        cx - rx,
        cy
    )
}

fn draw_icon_shapes(mut p: Painter, name: IconName) -> Painter {
    match name {
        IconName::Info => {
            p = circle(p, 12.0, 12.0, 10.0, false, true);
            p.stroke_svg("M12 16v-4").stroke_svg("M12 8h.01")
        }
        IconName::House => p
            .stroke_svg("M15 21v-8a1 1 0 0 0-1-1h-4a1 1 0 0 0-1 1v8")
            .stroke_svg("M3 10a2 2 0 0 1 .709-1.528l7-6a2 2 0 0 1 2.582 0l7 6A2 2 0 0 1 21 10v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"),
        IconName::LayoutDashboard => {
            p = round_rect(p, 3.0, 3.0, 7.0, 9.0, 1.0, false, true);
            p = round_rect(p, 14.0, 3.0, 7.0, 5.0, 1.0, false, true);
            p = round_rect(p, 14.0, 12.0, 7.0, 9.0, 1.0, false, true);
            round_rect(p, 3.0, 16.0, 7.0, 5.0, 1.0, false, true)
        }
        IconName::Rss => {
            p = p.stroke_svg("M4 11a9 9 0 0 1 9 9").stroke_svg("M4 4a16 16 0 0 1 16 16");
            circle(p, 5.0, 19.0, 1.0, false, true)
        }
        IconName::Activity => p.stroke_svg(
            "M22 12h-2.48a2 2 0 0 0-1.93 1.46l-2.35 8.36a.25.25 0 0 1-.48 0L9.24 2.18a.25.25 0 0 0-.48 0l-2.35 8.36A2 2 0 0 1 4.49 12H2",
        ),
        IconName::Settings => {
            p = p.stroke_svg("M9.671 4.136a2.34 2.34 0 0 1 4.659 0 2.34 2.34 0 0 0 3.319 1.915 2.34 2.34 0 0 1 2.33 4.033 2.34 2.34 0 0 0 0 3.831 2.34 2.34 0 0 1-2.33 4.033 2.34 2.34 0 0 0-3.319 1.915 2.34 2.34 0 0 1-4.659 0 2.34 2.34 0 0 0-3.32-1.915 2.34 2.34 0 0 1-2.33-4.033 2.34 2.34 0 0 0 0-3.831A2.34 2.34 0 0 1 6.35 6.051a2.34 2.34 0 0 0 3.319-1.915");
            circle(p, 12.0, 12.0, 3.0, false, true)
        }
        IconName::Power => p
            .stroke_svg("M12 2v10")
            .stroke_svg("M18.4 6.6a9 9 0 1 1-12.77.04"),
        IconName::ShieldCheck => p
            .stroke_svg("M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z")
            .stroke_svg("m9 12 2 2 4-4"),
        IconName::GitBranch => {
            p = p.stroke_svg("M15 6a9 9 0 0 0-9 9V3");
            p = circle(p, 18.0, 6.0, 3.0, false, true);
            circle(p, 6.0, 18.0, 3.0, false, true)
        }
        IconName::Network => {
            p = round_rect(p, 16.0, 16.0, 6.0, 6.0, 1.0, false, true);
            p = round_rect(p, 2.0, 16.0, 6.0, 6.0, 1.0, false, true);
            p = round_rect(p, 9.0, 2.0, 6.0, 6.0, 1.0, false, true);
            p.stroke_svg("M5 16v-3a1 1 0 0 1 1-1h12a1 1 0 0 1 1 1v3")
                .stroke_svg("M12 12V8")
        }
        IconName::Plus => p.stroke_svg("M5 12h14").stroke_svg("M12 5v14"),
        IconName::RefreshCw => p
            .stroke_svg("M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8")
            .stroke_svg("M21 3v5h-5")
            .stroke_svg("M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16")
            .stroke_svg("M8 16H3v5"),
        IconName::ChevronRight => p.stroke_svg("m9 18 6-6-6-6"),
        IconName::ChevronDown => p.stroke_svg("m6 9 6 6 6-6"),
        IconName::ChevronUp => p.stroke_svg("m18 15-6-6-6 6"),
        IconName::ArrowLeft => p.stroke_svg("m12 19-7-7 7-7").stroke_svg("M19 12H5"),
        IconName::EllipsisVertical => {
            p = circle(p, 12.0, 12.0, 1.0, false, true);
            p = circle(p, 12.0, 5.0, 1.0, false, true);
            circle(p, 12.0, 19.0, 1.0, false, true)
        }
        IconName::Ellipsis => {
            p = circle(p, 12.0, 12.0, 1.0, false, true);
            p = circle(p, 19.0, 12.0, 1.0, false, true);
            circle(p, 5.0, 12.0, 1.0, false, true)
        }
        IconName::Check => p.stroke_svg("M20 6 9 17l-5-5"),
        IconName::Circle => circle(p, 12.0, 12.0, 10.0, false, true),
        IconName::CircleCheck => {
            p = circle(p, 12.0, 12.0, 10.0, false, true);
            p.stroke_svg("m9 12 2 2 4-4")
        }
        IconName::X => p.stroke_svg("M18 6 6 18").stroke_svg("m6 6 12 12"),
        IconName::Download => p
            .stroke_svg("M12 15V3")
            .stroke_svg("M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4")
            .stroke_svg("m7 10 5 5 5-5"),
        IconName::FilePenLine => p
            .stroke_svg("M14.364 13.634a2 2 0 0 0-.506.854l-.837 2.87a.5.5 0 0 0 .62.62l2.87-.837a2 2 0 0 0 .854-.506l4.013-4.009a1 1 0 0 0-3.004-3.004z")
            .stroke_svg("M14.487 7.858A1 1 0 0 1 14 7V2")
            .stroke_svg("M20 19.645V20a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l2.516 2.516")
            .stroke_svg("M8 18h1"),
        IconName::Trash2 => p
            .stroke_svg("M10 11v6")
            .stroke_svg("M14 11v6")
            .stroke_svg("M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6")
            .stroke_svg("M3 6h18")
            .stroke_svg("M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"),
        IconName::History => p
            .stroke_svg("M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8")
            .stroke_svg("M3 3v5h5")
            .stroke_svg("M12 7v5l4 2"),
        IconName::Palette => {
            p = p.stroke_svg("M12 22a1 1 0 0 1 0-20 10 9 0 0 1 10 9 5 5 0 0 1-5 5h-2.25a1.75 1.75 0 0 0-1.4 2.8l.3.4a1.75 1.75 0 0 1-1.4 2.8z");
            p = circle(p, 13.5, 6.5, 0.5, true, true);
            p = circle(p, 17.5, 10.5, 0.5, true, true);
            p = circle(p, 6.5, 12.5, 0.5, true, true);
            circle(p, 8.5, 7.5, 0.5, true, true)
        }
        IconName::Archive => {
            p = round_rect(p, 2.0, 3.0, 20.0, 5.0, 1.0, false, true);
            p.stroke_svg("M4 8v11a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8")
                .stroke_svg("M10 12h4")
        }
        IconName::Database => {
            let e = ellipse_path(12.0, 5.0, 9.0, 3.0);
            p.stroke_svg(&e)
                .stroke_svg("M3 5V19A9 3 0 0 0 21 19V5")
                .stroke_svg("M3 12A9 3 0 0 0 21 12")
        }
        IconName::ScrollText => p
            .stroke_svg("M15 12h-5")
            .stroke_svg("M15 8h-5")
            .stroke_svg("M19 17V5a2 2 0 0 0-2-2H4")
            .stroke_svg("M8 21h12a2 2 0 0 0 2-2v-1a1 1 0 0 0-1-1H11a1 1 0 0 0-1 1v1a2 2 0 1 1-4 0V5a2 2 0 1 0-4 0v2a1 1 0 0 0 1 1h3"),
        IconName::Unplug => p
            .stroke_svg("m19 5 3-3")
            .stroke_svg("m2 22 3-3")
            .stroke_svg("M6.3 20.3a2.4 2.4 0 0 0 3.4 0L12 18l-6-6-2.3 2.3a2.4 2.4 0 0 0 0 3.4Z")
            .stroke_svg("M7.5 13.5 10 11")
            .stroke_svg("M10.5 16.5 13 14")
            .stroke_svg("m12 6 6 6 2.3-2.3a2.4 2.4 0 0 0 0-3.4l-2.6-2.6a2.4 2.4 0 0 0-3.4 0Z"),
        IconName::Stethoscope => {
            p = p
                .stroke_svg("M11 2v2")
                .stroke_svg("M5 2v2")
                .stroke_svg("M5 3H4a2 2 0 0 0-2 2v4a6 6 0 0 0 12 0V5a2 2 0 0 0-2-2h-1")
                .stroke_svg("M8 15a6 6 0 0 0 12 0v-3");
            circle(p, 20.0, 10.0, 2.0, false, true)
        }
        IconName::PawPrint => {
            p = circle(p, 11.0, 4.0, 2.0, false, true);
            p = circle(p, 18.0, 8.0, 2.0, false, true);
            p = circle(p, 20.0, 16.0, 2.0, false, true);
            p.stroke_svg("M9 10a5 5 0 0 1 5 5v3.5a3.5 3.5 0 0 1-6.84 1.045Q6.52 17.48 4.46 16.84A3.5 3.5 0 0 1 5.5 10Z")
        }
        IconName::Clock => {
            p = circle(p, 12.0, 12.0, 10.0, false, true);
            p.stroke_svg("M12 6v6l4 2")
        }
        IconName::QrCode => {
            p = round_rect(p, 3.0, 3.0, 5.0, 5.0, 1.0, false, true);
            p = round_rect(p, 16.0, 3.0, 5.0, 5.0, 1.0, false, true);
            p = round_rect(p, 3.0, 16.0, 5.0, 5.0, 1.0, false, true);
            p.stroke_svg("M21 16h-3a2 2 0 0 0-2 2v3")
                .stroke_svg("M21 21v.01")
                .stroke_svg("M12 7v3a2 2 0 0 1-2 2H7")
                .stroke_svg("M3 12h.01")
                .stroke_svg("M12 3h.01")
                .stroke_svg("M12 16v.01")
                .stroke_svg("M16 12h1")
                .stroke_svg("M21 12v.01")
                .stroke_svg("M12 21v-1")
        }
        IconName::Search => {
            p = p.stroke_svg("m21 21-4.34-4.34");
            circle(p, 11.0, 11.0, 8.0, false, true)
        }
        IconName::Zap => p.stroke_svg(
            "M4 14a1 1 0 0 1-.78-1.63l9.9-10.2a.5.5 0 0 1 .86.46l-1.92 6.02A1 1 0 0 0 13 10h7a1 1 0 0 1 .78 1.63l-9.9 10.2a.5.5 0 0 1-.86-.46l1.92-6.02A1 1 0 0 0 11 14z",
        ),
        IconName::TriangleAlert => p
            .stroke_svg("m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3")
            .stroke_svg("M12 9v4")
            .stroke_svg("M12 17h.01"),
        IconName::ArrowUp => p.stroke_svg("m5 12 7-7 7 7").stroke_svg("M12 19V5"),
        IconName::ArrowDown => p.stroke_svg("M12 5v14").stroke_svg("m19 12-7 7-7-7"),
        IconName::Square => round_rect(p, 3.0, 3.0, 18.0, 18.0, 2.0, false, true),
        IconName::Play => p.stroke_svg(
            "M5 5a2 2 0 0 1 3.008-1.728l11.997 6.998a2 2 0 0 1 .003 3.458l-12 7A2 2 0 0 1 5 19z",
        ),
        IconName::LoaderCircle => p.stroke_svg("M21 12a9 9 0 1 1-6.219-8.56"),
        IconName::FolderTree => p
            .stroke_svg("M20 10a1 1 0 0 0 1-1V6a1 1 0 0 0-1-1h-2.5a1 1 0 0 1-.8-.4l-.9-1.2A1 1 0 0 0 15 3h-2a1 1 0 0 0-1 1v5a1 1 0 0 0 1 1Z")
            .stroke_svg("M20 21a1 1 0 0 0 1-1v-3a1 1 0 0 0-1-1h-2.9a1 1 0 0 1-.88-.55l-.42-.85a1 1 0 0 0-.92-.6H13a1 1 0 0 0-1 1v5a1 1 0 0 0 1 1Z")
            .stroke_svg("M3 5a2 2 0 0 0 2 2h3")
            .stroke_svg("M3 3v13a2 2 0 0 0 2 2h3"),
        IconName::Github => p
            .stroke_svg("M15 22v-4a4.8 4.8 0 0 0-1-3.5c3 0 6-2 6-5.5.08-1.25-.27-2.48-1-3.5.28-1.15.28-2.35 0-3.5 0 0-1 0-3 1.5-2.64-.5-5.36-.5-8 0C6 2 5 2 5 2c-.3 1.15-.3 2.35 0 3.5A5.403 5.403 0 0 0 4 9c0 3.5 3 5.5 6 5.5-.39.49-.68 1.05-.85 1.65-.17.6-.22 1.23-.15 1.85v4")
            .stroke_svg("M9 18c-4.51 2-5-2-7-2"),
        IconName::ExternalLink => p
            .stroke_svg("M15 3h6v6")
            .stroke_svg("M10 14 21 3")
            .stroke_svg("M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"),
        IconName::FileText => p
            .stroke_svg("M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2z")
            .stroke_svg("M14 2v5a1 1 0 0 0 1 1h5")
            .stroke_svg("M10 9H8")
            .stroke_svg("M16 13H8")
            .stroke_svg("M16 17H8"),
        IconName::FileUp => p
            .stroke_svg("M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2z")
            .stroke_svg("M14 2v5a1 1 0 0 0 1 1h5")
            .stroke_svg("M12 12v6")
            .stroke_svg("m15 15-3-3-3 3"),
        IconName::Eye => {
            p = p.stroke_svg("M2.062 12.348a1 1 0 0 1 0-.696 10.75 10.75 0 0 1 19.876 0 1 1 0 0 1 0 .696 10.75 10.75 0 0 1-19.876 0");
            circle(p, 12.0, 12.0, 3.0, false, true)
        }
        IconName::EyeOff => p
            .stroke_svg("M10.733 5.076a10.744 10.744 0 0 1 11.205 6.575 1 1 0 0 1 0 .696 10.747 10.747 0 0 1-1.444 2.49")
            .stroke_svg("M14.084 14.158a3 3 0 0 1-4.242-4.242")
            .stroke_svg("M17.479 17.499a10.75 10.75 0 0 1-15.417-5.151 1 1 0 0 1 0-.696 10.75 10.75 0 0 1 4.446-5.143")
            .stroke_svg("m2 2 20 20"),
        IconName::Save => p
            .stroke_svg("M15.2 3a2 2 0 0 1 1.4.6l3.8 3.8a2 2 0 0 1 .6 1.4V19a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2z")
            .stroke_svg("M17 21v-7a1 1 0 0 0-1-1H8a1 1 0 0 0-1 1v7")
            .stroke_svg("M7 3v4a1 1 0 0 0 1 1h7"),
        IconName::RotateCcw => p
            .stroke_svg("M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8")
            .stroke_svg("M3 3v5h5"),
        IconName::ListFilter => p
            .stroke_svg("M2 5h20")
            .stroke_svg("M6 12h12")
            .stroke_svg("M9 19h6"),
        IconName::ScanQrCode => {
            p = p
                .stroke_svg("M17 12v4a1 1 0 0 1-1 1h-4")
                .stroke_svg("M17 3h2a2 2 0 0 1 2 2v2")
                .stroke_svg("M17 8V7")
                .stroke_svg("M21 17v2a2 2 0 0 1-2 2h-2")
                .stroke_svg("M3 7V5a2 2 0 0 1 2-2h2")
                .stroke_svg("M7 17h.01")
                .stroke_svg("M7 21H5a2 2 0 0 1-2-2v-2");
            round_rect(p, 7.0, 7.0, 5.0, 5.0, 1.0, false, true)
        }
        IconName::PanelLeft => {
            p = round_rect(p, 3.0, 3.0, 18.0, 18.0, 2.0, false, true);
            p.stroke_svg("M9 3v18")
        }
        IconName::Globe => {
            p = circle(p, 12.0, 12.0, 10.0, false, true);
            p.stroke_svg("M2 12h20")
                .stroke_svg("M12 2a15.3 15.3 0 0 1 4 10 15.3 15.3 0 0 1-4 10 15.3 15.3 0 0 1-4-10 15.3 15.3 0 0 1 4-10z")
        }
        IconName::Layers => p
            .stroke_svg("m12.83 2.18a2 2 0 0 0-1.66 0L2.6 6.08a1 1 0 0 0 0 1.83l8.58 3.91a2 2 0 0 0 1.66 0l8.58-3.9a1 1 0 0 0 0-1.83Z")
            .stroke_svg("m22 17.65-9.17 4.16a2 2 0 0 1-1.66 0L2 17.65")
            .stroke_svg("m22 12.65-9.17 4.16a2 2 0 0 1-1.66 0L2 12.65"),
        IconName::SlidersHorizontal => p
            .stroke_svg("M21 4h-7")
            .stroke_svg("M10 4H3")
            .stroke_svg("M21 12h-9")
            .stroke_svg("M8 12H3")
            .stroke_svg("M21 20h-5")
            .stroke_svg("M12 20H3")
            .stroke_svg("M14 2v4")
            .stroke_svg("M8 10v4")
            .stroke_svg("M16 18v4"),
        IconName::Copy => {
            p = round_rect(p, 8.0, 8.0, 14.0, 14.0, 2.0, false, true);
            p.stroke_svg("M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2")
        }
        IconName::Link => p
            .stroke_svg("M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71")
            .stroke_svg("M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71"),
        IconName::Pause => {
            p = round_rect(p, 14.0, 4.0, 4.0, 16.0, 1.0, false, true);
            round_rect(p, 6.0, 4.0, 4.0, 16.0, 1.0, false, true)
        }
        IconName::Stop => round_rect(p, 6.0, 6.0, 12.0, 12.0, 2.4, true, false),
    }
}

pub fn icon(name: IconName, sz: f32, col: AdaptiveColor) -> AnyElement {
    icon_with_stroke(name, sz, col, 1.9)
}

pub fn icon_with_stroke(
    name: IconName,
    sz: f32,
    col: AdaptiveColor,
    stroke_width: f32,
) -> AnyElement {
    let scale = sz / 24.0;
    canvas(move || {
        let resolved: Hsla = if dark() { col.dark } else { col.light };
        let p = Painter::new()
            .save()
            .scale(scale, scale)
            .stroke_color(resolved)
            .fill_color(resolved)
            .line_width(stroke_width)
            .line_cap(LineCap::Round)
            .line_join(LineJoin::Round);
        draw_icon_shapes(p, name).restore()
    })
    .w(px(sz))
    .h(px(sz))
    .pointer_events(PointerEvents::None)
    .into_element()
}
