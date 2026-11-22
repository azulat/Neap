//! Neap: Native, lightweight, cross-platform Tidal desktop client.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod icons;
pub mod message;
pub mod platform;
pub mod pointer;
pub mod state;
pub mod storage;
pub mod theme;
pub mod views;

use app::Neap;

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

pub fn main() -> iced::Result {
    // On Windows, prefer native DirectX 12 if WGPU_BACKEND is not explicitly set.
    #[cfg(target_os = "windows")]
    if std::env::var("WGPU_BACKEND").is_err() {
        std::env::set_var("WGPU_BACKEND", "dx12");
    }

    // Decouple render presentation from strict blocking VSync during Windows modal
    // message loops (e.g. window dragging/moving) to guarantee smooth, fluid window movement.
    #[cfg(target_os = "windows")]
    if std::env::var("ICED_PRESENT_MODE").is_err() {
        std::env::set_var("ICED_PRESENT_MODE", "immediate");
    }

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| {
                tracing_subscriber::EnvFilter::new(
                    "info,wgpu=warn,wgpu_hal=warn,naga=warn,wgpu_core=warn",
                )
            }),
        )
        .init();

    tracing::info!("Starting Neap client...");

    if let Err(err) = storage::StoragePaths::ensure_dirs_exist() {
        tracing::warn!("Failed to initialize storage directories: {}", err);
    }

    let settings = storage::UserSettings::load_or_default();
    let initial_size = iced::Size::new(settings.window_width, settings.window_height);
    let initial_position = match (settings.window_x, settings.window_y) {
        (Some(x), Some(y)) => {
            iced::window::Position::Specific(iced::Point::new(x as f32, y as f32))
        }
        _ => iced::window::Position::Centered,
    };

    iced::application("Neap", Neap::update, Neap::view)
        .window(iced::window::Settings {
            size: initial_size,
            position: initial_position,
            min_size: Some(iced::Size::new(900.0, 600.0)),
            exit_on_close_request: false,
            ..Default::default()
        })
        .font(include_bytes!("../fonts/wqy-microhei.ttc").as_slice())
        .default_font(theme::FONT_MONO)
        .subscription(Neap::subscription)
        .run_with(Neap::new)
}

#[cfg(test)]
mod tests {
    #[test]
    fn test_embedded_multilingual_font_coverage() {
        let mut db = fontdb::Database::new();
        let bytes = include_bytes!("../fonts/wqy-microhei.ttc");
        assert!(bytes.len() > 1_000_000, "Embedded font size must be valid");
        assert_eq!(
            &bytes[0..4],
            b"ttcf",
            "Must have valid TTC collection header"
        );

        db.load_font_data(bytes.to_vec());

        let id = db.query(&fontdb::Query {
            families: &[fontdb::Family::Name("WenQuanYi Micro Hei Mono")],
            weight: fontdb::Weight::NORMAL,
            stretch: fontdb::Stretch::Normal,
            style: fontdb::Style::Normal,
        });

        assert!(
            id.is_some(),
            "fontdb must find 'WenQuanYi Micro Hei Mono' in TTC"
        );

        db.with_face_data(id.unwrap(), |font_data, face_index| {
            let face = ttf_parser::Face::parse(font_data, face_index).expect("Parse font face");
            // Latin
            assert!(face.glyph_index('A').is_some(), "Must have Latin 'A'");
            assert!(face.glyph_index('z').is_some(), "Must have Latin 'z'");
            // Russian / Cyrillic
            assert!(face.glyph_index('Б').is_some(), "Must have Russian 'Б'");
            assert!(face.glyph_index('я').is_some(), "Must have Russian 'я'");
            assert!(face.glyph_index('К').is_some(), "Must have Russian 'К'");
            assert!(face.glyph_index('и').is_some(), "Must have Russian 'и'");
            assert!(face.glyph_index('н').is_some(), "Must have Russian 'н'");
            assert!(face.glyph_index('о').is_some(), "Must have Russian 'о'");
            // Japanese (Hiragana, Katakana, Kanji)
            assert!(
                face.glyph_index('あ').is_some(),
                "Must have Japanese Hiragana 'あ'"
            );
            assert!(
                face.glyph_index('ア').is_some(),
                "Must have Japanese Katakana 'ア'"
            );
            assert!(
                face.glyph_index('東').is_some(),
                "Must have Japanese Kanji '東'"
            );
            assert!(
                face.glyph_index('京').is_some(),
                "Must have Japanese Kanji '京'"
            );
            // Chinese (Simplified and Traditional)
            assert!(
                face.glyph_index('爱').is_some(),
                "Must have Simplified Chinese '爱'"
            );
            assert!(
                face.glyph_index('国').is_some(),
                "Must have Simplified Chinese '国'"
            );
            assert!(
                face.glyph_index('愛').is_some(),
                "Must have Traditional Chinese '愛'"
            );
            assert!(
                face.glyph_index('國').is_some(),
                "Must have Traditional Chinese '國'"
            );
            assert!(
                face.number_of_glyphs() > 40_000,
                "Font must contain comprehensive CJK glyph set"
            );
        });
    }
}
