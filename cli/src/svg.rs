// Copyright 2026 held by the developer, SungJo Kim (sjkim@whatap.io)
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.
//
// SPDX-License-Identifier: Apache-2.0

//! A drawn screen (ratatui buffer) as an SVG picture of a terminal window,
//! for the screenshots in the README. Every character sits at its own cell,
//! so Korean and other wide characters line up whatever font the viewer has.

use ratatui::buffer::Buffer;
use ratatui::style::{Color, Modifier};
use unicode_width::UnicodeWidthStr;

const CW: f32 = 8.6; // cell width
const CH: f32 = 18.0; // cell height
const PAD: f32 = 14.0;
const BAR: f32 = 30.0; // window title bar
const BG: &str = "#1d1f21";
const FG: &str = "#d8d8d8";

/// xterm's 256-color palette.
fn indexed(i: u8) -> String {
    const BASE: [&str; 16] = [
        "#1d1f21", "#cc6666", "#8fbf6a", "#d9b44a", "#5f87d7", "#b294bb", "#5fb3b3", "#c5c8c6", "#6c6f73", "#f07178",
        "#b5e07a", "#f0d36c", "#82aaff", "#d7a6e0", "#89ddff", "#ffffff",
    ];
    match i {
        0..=15 => BASE[i as usize].into(),
        16..=231 => {
            let i = i - 16;
            let v = |c: u8| if c == 0 { 0 } else { 55 + c * 40 };
            format!("#{:02x}{:02x}{:02x}", v(i / 36), v((i / 6) % 6), v(i % 6))
        }
        _ => {
            let g = 8 + (i - 232) * 10;
            format!("#{g:02x}{g:02x}{g:02x}")
        }
    }
}

fn color(c: Color) -> Option<String> {
    Some(match c {
        Color::Reset => return None,
        Color::Black => indexed(0),
        Color::Red => indexed(1),
        Color::Green => indexed(2),
        Color::Yellow => indexed(3),
        Color::Blue => indexed(4),
        Color::Magenta => indexed(5),
        Color::Cyan => indexed(6),
        Color::Gray => indexed(7),
        Color::DarkGray => indexed(8),
        Color::LightRed => indexed(9),
        Color::LightGreen => indexed(10),
        Color::LightYellow => indexed(11),
        Color::LightBlue => indexed(12),
        Color::LightMagenta => indexed(13),
        Color::LightCyan => indexed(14),
        Color::White => indexed(15),
        Color::Indexed(i) => indexed(i),
        Color::Rgb(r, g, b) => format!("#{r:02x}{g:02x}{b:02x}"),
    })
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

pub fn render(buf: &Buffer, title: &str) -> String {
    let (w, h) = (buf.area.width as usize, buf.area.height as usize);
    let width = PAD * 2.0 + CW * w as f32;
    let height = BAR + PAD * 2.0 + CH * h as f32;
    let mut out = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" viewBox=\"0 0 {width} {height}\" \
         font-family=\"ui-monospace, 'SF Mono', Menlo, Consolas, 'D2Coding', 'Noto Sans Mono CJK KR', monospace\" font-size=\"14\">\n\
         <rect width=\"{width}\" height=\"{height}\" rx=\"10\" fill=\"{BG}\"/>\n\
         <rect width=\"{width}\" height=\"{BAR}\" rx=\"10\" fill=\"#2b2d30\"/><rect y=\"20\" width=\"{width}\" height=\"10\" fill=\"#2b2d30\"/>\n\
         <circle cx=\"20\" cy=\"15\" r=\"6\" fill=\"#ff5f57\"/><circle cx=\"40\" cy=\"15\" r=\"6\" fill=\"#febc2e\"/><circle cx=\"60\" cy=\"15\" r=\"6\" fill=\"#28c840\"/>\n\
         <text x=\"{}\" y=\"20\" fill=\"#9a9a9a\" text-anchor=\"middle\" font-size=\"13\">{}</text>\n",
        width / 2.0,
        esc(title)
    );
    let mut text = String::new();
    for y in 0..h {
        let mut skip = 0;
        for x in 0..w {
            let cell = &buf[(x as u16, y as u16)];
            let sym = cell.symbol();
            let cw = sym.width().max(1);
            let mods = cell.modifier;
            let (mut fg, mut bg) = (color(cell.fg), color(cell.bg));
            if mods.contains(Modifier::REVERSED) {
                std::mem::swap(&mut fg, &mut bg);
                fg = fg.or(Some(BG.into()));
                bg = bg.or(Some(FG.into()));
            }
            let px = PAD + CW * x as f32;
            let py = BAR + PAD + CH * y as f32;
            if skip > 0 {
                skip -= 1;
                continue;
            }
            if let Some(b) = &bg {
                out += &format!("<rect x=\"{px:.1}\" y=\"{py:.1}\" width=\"{:.1}\" height=\"{CH}\" fill=\"{b}\"/>\n", CW * cw as f32 + 0.5);
            }
            skip = cw - 1;
            if sym.trim().is_empty() {
                continue;
            }
            let fg = fg.unwrap_or_else(|| FG.into());
            let mut attrs = String::new();
            if mods.contains(Modifier::BOLD) {
                attrs += " font-weight=\"bold\"";
            }
            if mods.contains(Modifier::DIM) {
                attrs += " opacity=\"0.6\"";
            }
            if mods.contains(Modifier::UNDERLINED) {
                attrs += " text-decoration=\"underline\"";
            }
            if cw > 1 {
                attrs += &format!(" textLength=\"{:.1}\" lengthAdjust=\"spacingAndGlyphs\"", CW * cw as f32);
            }
            text += &format!("<text x=\"{px:.1}\" y=\"{:.1}\" fill=\"{fg}\"{attrs}>{}</text>\n", py + 13.5, esc(sym));
        }
    }
    out += &text;
    out += "</svg>\n";
    out
}
