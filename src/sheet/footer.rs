use super::{
    MARGIN, Project, Statistics,
    canvas::{Canvas, Fonts, INK, MUTED},
    grid::number,
    song::Song,
    timestamp,
};
use std::ops::Range;

pub fn height(width: u32) -> u32 {
    match width {
        0..640 => 250,
        640..1200 => 170,
        _ => 188,
    }
}

fn table(
    sheet: &mut Canvas,
    fonts: &Fonts,
    at: (u32, u32),
    width: u32,
    size: f32,
    rows: &[(&str, String)],
) {
    let (x, y) = at;
    let label_width = (4.4 * size) as u32;
    let value_x = x + label_width + size as u32 / 2 + 3;
    let step = (size * 1.14).round() as u32;
    for (i, (label, value)) in rows.iter().enumerate() {
        let y = y + i as u32 * step;
        sheet.text(fonts, (x, y), label, size, INK, label_width);
        sheet.text(fonts, (x + label_width, y), ":", size, INK, size as u32 / 2);
        sheet.text(
            fonts,
            (value_x, y),
            value,
            size,
            INK,
            (x + width).saturating_sub(value_x),
        );
    }
}

pub fn draw(sheet: &mut Canvas, project: &Project, info: &Song, fonts: &Fonts, song: Range<f64>) {
    let width = sheet.width;
    let h = height(width);
    let top = sheet.height - h;
    // A translucent strip keeps the song art visible under the entire footer.
    use std::fmt::Write;
    write!(
        sheet.body,
        r##"<rect y="{top}" width="{width}" height="{h}" fill="#edf2f3" opacity=".82"/>"##
    )
    .unwrap();
    sheet.rect(0., top as f32, width as f32, 1., [149, 164, 172]);

    let compact = width < 640;
    let wide = width >= 1200;
    let size = if wide {
        28.
    } else if compact {
        17.
    } else {
        21.
    };
    let left_table = (size * 8.) as u32;
    let right_table = (size * 10.5) as u32;
    // The statistics, song data and signature share one right-anchored block.
    let tables_x = width - MARGIN - left_table - right_table;
    let table_y = sheet.height
        - if wide {
            182
        } else if compact {
            130
        } else {
            150
        };
    let title_end = if compact {
        width - MARGIN
    } else {
        tables_x - MARGIN
    };
    let mut x = MARGIN;
    if info.cover.is_some() {
        let side = if wide { h - 2 * MARGIN } else { 64 };
        sheet.sprite(
            "jacket",
            [x as f32, (top + MARGIN) as f32, side as f32, side as f32],
            1.,
        );
        x += side + MARGIN;
    }
    let text_width = title_end - x;
    let mut y = top + 9;
    let title_size = if wide { 44. } else { 26. };
    sheet.text(fonts, (x, y), &info.title, title_size, INK, text_width);
    y += title_size as u32 + 4;
    for (prefix, credit) in [
        ("Artist", &info.artist),
        ("Chart by", &info.designer),
        ("Jacket by", &info.illustrator),
    ] {
        if !credit.is_empty() {
            let s = if wide { 25. } else { 16. };
            sheet.text(
                fonts,
                (x, y),
                &format!("{prefix}  {credit}"),
                s,
                MUTED,
                text_width,
            );
            y += s as u32 + 2;
        }
    }
    sheet.text(
        fonts,
        (x, y + 2),
        &format!("{} – {}", timestamp(song.start), timestamp(song.end)),
        if wide { 21. } else { 15. },
        MUTED,
        text_width,
    );

    let stats = Statistics::new(
        &project.chart,
        song.start - f64::from(project.chart.offset)..song.end - f64::from(project.chart.offset),
    );
    let total = stats.tap + stats.sky + stats.hold + stats.arc;
    table(
        sheet,
        fonts,
        (tables_x, table_y),
        left_table,
        size,
        &[
            ("Combo", total.to_string()),
            ("Tap", stats.tap.to_string()),
            ("ArcTap", stats.sky.to_string()),
            ("Hold", stats.hold.to_string()),
            ("Arc", stats.arc.to_string()),
        ],
    );
    let duration = (song.end - song.start).round() as u64;
    table(
        sheet,
        fonts,
        (tables_x + left_table, table_y),
        right_table,
        size,
        &[
            (
                "Duration",
                format!(
                    "{}:{:02}.{}",
                    duration / 60000,
                    duration / 1000 % 60,
                    duration / 100 % 10
                ),
            ),
            ("BPM", info.bpm.clone()),
            ("Base BPM", number(project.base_bpm())),
            ("Level", info.level.clone()),
            ("Constant", info.constant.clone()),
        ],
    );
    let signature_size = if wide { 20. } else { 16. };
    sheet.right_text(
        fonts,
        (width - MARGIN, sheet.height - signature_size as u32 - 5),
        "arc-exporter · YinMo19",
        signature_size,
        MUTED,
    );
}
