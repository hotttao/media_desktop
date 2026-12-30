//! Local vector art and offline favicons keep the window independent of site availability.
use super::{Color, Element, Site};
use iced::widget::{image, svg};
use std::sync::LazyLock;

#[derive(Clone, Copy)]
pub(super) enum Glyph {
    Browser,
    Picture,
    Users,
    Globe,
    Help,
    Sliders,
    Panel,
    Extensions,
    Refresh,
    Plus,
    Search,
    More,
    Close,
    Edit,
    External,
    Next,
    Copy,
    Power,
    Trash,
    Check,
    Server,
    Shield,
    Monitor,
    Filter,
    Arrow,
    Back,
}

pub(super) fn glyph<M: 'static>(kind: Glyph, size: u32, color: Color) -> Element<'static, M> {
    use Glyph::*;
    let path = match kind {
        Picture => {
            "M5 3h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2ZM3 17l6-6 4 4 3-3 5 5M14 8a1.2 1.2 0 1 0 2.4 0 1.2 1.2 0 0 0-2.4 0Z"
        }
        Browser => "M5 4h14q2 0 2 2v12q0 2-2 2H5q-2 0-2-2V6q0-2 2-2ZM3 9h18M6.3 6.6h.2m2.6 0h.2",
        Users => {
            "M15 20v-1.5c0-3.1-2.2-4.7-6.5-4.7S2 15.4 2 18.5V20M12.2 7.3a3.7 3.7 0 1 1-7.4 0 3.7 3.7 0 1 1 7.4 0ZM16 4a3.7 3.7 0 0 1 0 7.1M17.8 14c2.8.6 4.2 2 4.2 4.5V20"
        }
        Globe => {
            "M21.5 12a9.5 9.5 0 1 1-19 0 9.5 9.5 0 1 1 19 0ZM2.6 12h18.8M12 2.5c5.2 5 5.2 14 0 19-5.2-5-5.2-14 0-19Z"
        }
        Help => {
            "M21.5 12a9.5 9.5 0 1 1-19 0 9.5 9.5 0 1 1 19 0ZM9.2 9a2.85 2.85 0 0 1 5.6.8c-.2 2.5-2.8 2-2.8 4.1M12 17h.1"
        }
        Sliders => {
            "M3 6h3m6 0h9M3 12h10m6 0h2M3 18h5m6 0h7M11 6a2.2 2.2 0 1 1-4.4 0 2.2 2.2 0 1 1 4.4 0ZM18.4 12a2.2 2.2 0 1 1-4.4 0 2.2 2.2 0 1 1 4.4 0ZM13 18a2.2 2.2 0 1 1-4.4 0 2.2 2.2 0 1 1 4.4 0Z"
        }
        Extensions => {
            "M4 6h5V5a3 3 0 1 1 6 0v1h4v5h1a2.5 2.5 0 0 1 0 5h-1v5h-5v-1a2.5 2.5 0 0 0-5 0v1H4v-5h1a2.5 2.5 0 0 0 0-5H4Z"
        }
        Panel => "M5 4h14q2 0 2 2v12q0 2-2 2H5q-2 0-2-2V6q0-2 2-2ZM9 4v16",
        Refresh => "M20.5 10A8.5 8.5 0 1 0 19 17M20.5 4v6h-6",
        Plus => "M12 4v16M4 12h16",
        Search => "M17.5 10.5a7 7 0 1 1-14 0 7 7 0 1 1 14 0ZM15.7 15.7 21 21",
        More => {
            "M5 11.3a.7.7 0 1 0 0 1.4.7.7 0 1 0 0-1.4ZM12 11.3a.7.7 0 1 0 0 1.4.7.7 0 1 0 0-1.4ZM19 11.3a.7.7 0 1 0 0 1.4.7.7 0 1 0 0-1.4Z"
        }
        Close => "M6 6 18 18M18 6 6 18",
        Edit => "M4 15 15.5 3.5q1.5-1.5 3 0l2 2q1.5 1.5 0 3L9 20l-6 1ZM14 5l5 5",
        External => "M6 18 18 6M7 6h11v11",
        Next => "M9 5.5 15.5 12 9 18.5",
        Copy => {
            "M10 8h9q2 0 2 2v9q0 2-2 2h-9q-2 0-2-2v-9q0-2 2-2ZM4 16q-1 0-1-2V5q0-2 2-2h9q2 0 2 1"
        }
        Power => "M12 2v10M6.2 5.5a9 9 0 1 0 11.6 0",
        Trash => "M3 6h18M9 6V3h6v3M5.5 6l1 14h11l1-14M10 10v6M14 10v6",
        Check => "M4 12.5 9 17.5 20 6.5",
        Server => {
            "M4 3h16q1 0 1 1v5q0 1-1 1H4q-1 0-1-1V4q0-1 1-1ZM4 14h16q1 0 1 1v5q0 1-1 1H4q-1 0-1-1v-5q0-1 1-1ZM7 6.5h.4M7 17.5h.4"
        }
        Shield => "M12 2.5 20 6v5c0 5-3.3 8.2-8 10.5C7.3 19.2 4 16 4 11V6ZM8.5 11.8l2.4 2.4 4.8-5",
        Monitor => "M5 4h14q2 0 2 2v10q0 2-2 2H5q-2 0-2-2V6q0-2 2-2ZM12 18v3M8 21h8",
        Filter => "M3 5h18M6 12h12M10 19h4",
        Arrow => "M4 12h16m-6-6 6 6-6 6",
        Back => "M20 12H4m6-6-6 6 6 6",
    };
    let markup = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path fill="none" stroke="black" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" d="{path}"/></svg>"#
    );
    svg(svg::Handle::from_memory(markup.into_bytes()))
        .width(size)
        .height(size)
        .style(move |_, _| svg::Style { color: Some(color) })
        .into()
}

pub(super) fn logo<M: 'static>(size: u32) -> Element<'static, M> {
    svg(svg::Handle::from_memory(
        include_bytes!("../../assets/mark.svg").as_slice(),
    ))
    .width(size)
    .height(size)
    .into()
}

pub(super) fn portrait<M: 'static>(id: &str, size: u32) -> Element<'static, M> {
    let variant = id
        .get(..2)
        .and_then(|s| u8::from_str_radix(s, 16).ok())
        .unwrap_or_default()
        % 5;
    let doc = match variant {
        1 => include_str!("../../assets/night.svg"),
        2 => include_str!("../../assets/coast.svg"),
        3 => include_str!("../../assets/desert.svg"),
        4 => include_str!("../../assets/mountain.svg"),
        _ => include_str!("../../assets/landscape.svg"),
    };
    svg(svg::Handle::from_memory(doc.as_bytes()))
        .width(size)
        .height(size)
        .into()
}

pub(super) fn site_icon<M: 'static>(site: Site, size: u32) -> Element<'static, M> {
    static DOUBAO: LazyLock<image::Handle> = LazyLock::new(|| {
        image::Handle::from_bytes(include_bytes!("../../assets/doubao.png").as_slice())
    });
    static MUSE: LazyLock<image::Handle> = LazyLock::new(|| {
        image::Handle::from_bytes(include_bytes!("../../assets/muse.png").as_slice())
    });
    let logo = match site {
        Site::Doubao => &*DOUBAO,
        Site::Muse => &*MUSE,
    };
    image(logo.clone()).width(size).height(size).into()
}
