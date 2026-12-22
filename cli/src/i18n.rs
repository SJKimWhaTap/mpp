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

//! UI language: English (default), Korean, Japanese or Simplified Chinese,
//! switchable at run time (s ▸ Language).
//!
//! Strings sit next to their use as `tr("한국어", "English", "日本語", "中文")`
//! (Korean first for historical reasons), so a missing translation is
//! impossible by construction. Dates and times follow the language too
//! (see `format`).

use std::cell::Cell;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    En,
    Ko,
    Ja,
    Zh,
}

impl Lang {
    pub const ALL: [Lang; 4] = [Lang::En, Lang::Ko, Lang::Ja, Lang::Zh];

    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Ko => "ko",
            Lang::Ja => "ja",
            Lang::Zh => "zh",
        }
    }

    /// The language's own name, for the settings menu.
    pub fn native_name(self) -> &'static str {
        match self {
            Lang::En => "English",
            Lang::Ko => "한국어",
            Lang::Ja => "日本語",
            Lang::Zh => "中文 (简体)",
        }
    }

    pub fn from_code(s: &str) -> Option<Lang> {
        match s.trim() {
            "en" => Some(Lang::En),
            "ko" => Some(Lang::Ko),
            "ja" => Some(Lang::Ja),
            "zh" => Some(Lang::Zh),
            _ => None,
        }
    }

    /// The language of a locale or language tag ("ko_KR.UTF-8", "ja-JP",
    /// "zh-Hans-CN", "en_US"). `None` for C/POSIX and unknown languages.
    pub fn from_tag(tag: &str) -> Option<Lang> {
        let t = tag.trim().to_ascii_lowercase();
        let base = t.split(['_', '-', '.', '@']).next().unwrap_or("");
        match base {
            "ko" => Some(Lang::Ko),
            "ja" => Some(Lang::Ja),
            "zh" => Some(Lang::Zh),
            "en" => Some(Lang::En),
            _ => None,
        }
    }

    /// Default from the system's preferred languages ("ko-KR", "en-US", ...):
    /// the first one mpp has, else English.
    pub fn from_preferred<'a>(langs: impl Iterator<Item = &'a str>) -> Lang {
        langs.filter_map(Lang::from_tag).next().unwrap_or(Lang::En)
    }
}

// The UI runs on the main thread only; thread-local keeps tests independent.
thread_local! {
    static LANG: Cell<Lang> = const { Cell::new(Lang::En) };
}

pub fn lang() -> Lang {
    LANG.with(Cell::get)
}

pub fn set_lang(l: Lang) {
    LANG.with(|c| c.set(l));
}

pub fn tr(ko: &'static str, en: &'static str, ja: &'static str, zh: &'static str) -> &'static str {
    match lang() {
        Lang::En => en,
        Lang::Ko => ko,
        Lang::Ja => ja,
        Lang::Zh => zh,
    }
}

/// `trf!("{n}개 복사", "Copied {n}", "{n} 件コピー", "已复制 {n} 项")`: formatted.
#[macro_export]
macro_rules! trf {
    ($ko:literal, $en:literal, $ja:literal, $zh:literal $(, $arg:expr)* $(,)?) => {
        match $crate::i18n::lang() {
            $crate::i18n::Lang::En => format!($en $(, $arg)*),
            $crate::i18n::Lang::Ko => format!($ko $(, $arg)*),
            $crate::i18n::Lang::Ja => format!($ja $(, $arg)*),
            $crate::i18n::Lang::Zh => format!($zh $(, $arg)*),
        }
    };
}

/// A verb in every language (ko, en, ja, zh), for operation reports.
pub type Verb = (&'static str, &'static str, &'static str, &'static str);

pub fn verb(v: Verb) -> &'static str {
    tr(v.0, v.1, v.2, v.3)
}

/// Text for an operation report.
pub fn report_summary(r: &mpp_fs::Report, v: Verb) -> String {
    use mpp_fs::SkipReason;
    let total = r.done.len() + r.skipped.len() + r.failed.len() + r.cancelled.len();
    let done = r.done.len();
    let taken = r.skipped.iter().filter(|(_, x)| *x == SkipReason::NameTaken).count();
    let changed = r.skipped.len() - taken;
    let (failed, cancelled) = (r.failed.len(), r.cancelled.len());
    let verb = verb(v);
    let mut s = trf!(
        "{total}개 중 {done}개 {verb} 완료",
        "{verb} {done} of {total}",
        "{total} 件中 {done} 件を{verb}",
        "已{verb} {done}/{total} 项"
    );
    if taken > 0 {
        s += &trf!(" / {taken}개 이름 중복", " / {taken} name conflicts", " / 名前の重複 {taken} 件", " / {taken} 项重名");
    }
    if changed > 0 {
        s += &trf!(
            " / {changed}개 변경되어 건너뜀",
            " / {changed} skipped (changed)",
            " / 変更のため {changed} 件スキップ",
            " / {changed} 项已更改而跳过"
        );
    }
    if failed > 0 {
        s += &trf!(" / {failed}개 실패", " / {failed} failed", " / {failed} 件失敗", " / {failed} 项失败");
    }
    if cancelled > 0 {
        s += &trf!(" / {cancelled}개 중단", " / {cancelled} cancelled", " / {cancelled} 件中止", " / {cancelled} 项已取消");
    }
    s
}

pub fn plan_error(e: &mpp_fs::PlanError) -> String {
    use mpp_fs::PlanError::*;
    match e {
        Empty => tr("작업할 항목이 없습니다", "Nothing to work on", "対象の項目がありません", "没有可操作的项目").into(),
        DestNotFolder => tr("목적지가 폴더가 아닙니다", "The destination is not a folder", "宛先がフォルダではありません", "目标不是文件夹").into(),
        SameFolder => tr(
            "출발지와 목적지가 같은 폴더입니다",
            "Source and destination are the same folder",
            "元と宛先が同じフォルダです",
            "源和目标是同一个文件夹",
        )
        .into(),
        IntoItself(n) => trf!(
            "'{n}' 폴더를 자기 안으로 옮길 수 없습니다",
            "Cannot put folder '{n}' inside itself",
            "フォルダ「{n}」をそれ自身の中に入れることはできません",
            "无法将文件夹“{n}”放入其自身"
        ),
        CrossVolumeMove => tr(
            "다른 볼륨으로는 이동할 수 없습니다. 복사(C)를 사용하세요",
            "Cannot move to another volume. Use Copy (C)",
            "別のボリュームへは移動できません。コピー (C) を使ってください",
            "无法移动到其他卷。请使用复制（C）",
        )
        .into(),
        Io(e) => e.clone(),
    }
}

/// The non-key part of the help screen (keys come from the keymap).
pub fn mouse_help() -> String {
    const KO: &[&str] = &[
        "  한글 입력 상태에서도 같은 자리의 키로 동작합니다 (ㅡ=M, ㅊ=C, ㅍ=V …).",
        "  단, 터미널이 한글을 조합하는 중에는 키가 늦게 들어올 수 있습니다.",
        "",
        "단축키 바꾸기",
        "  s 설정 ▸ 단축키 편집, 또는 아래 파일을 직접 고칩니다. 저장하면 바로 적용됩니다.",
        "  예) copy = ctrl-c, cmd-c     input.paste = ctrl-v, cmd-v",
        "  ⌘키는 터미널이 넘겨줄 때만 됩니다(⌘V 붙여넣기는 어디서나 됨).",
        "  FILE",
        "",
        "마우스",
        "  클릭                         커서 이동",
        "  패널 맨 위 경로 클릭         그 자리에서 경로 편집: Enter 이동",
        "  더블클릭                     열기",
        "  ✓ 칸 클릭, Ctrl·⌥클릭        체크 켜기/끄기",
        "  ⇧클릭                        커서부터 범위 체크 (같은 줄을 다시 ⇧클릭하면 해제)",
        "  오른쪽 클릭                  메뉴",
        "  휠                           스크롤",
        "  하단 단축키                  클릭해도 실행",
        "",
        "  터미널이 ⌥·⇧클릭을 텍스트 선택에 쓰면 mpp에 전달되지 않습니다.",
        "  그때는 ✓ 칸 클릭이나 Ctrl클릭을 쓰세요.",
    ];
    const EN: &[&str] = &[
        "  Keys also work with the Korean input source on (ㅡ=M, ㅊ=C, ㅍ=V …),",
        "  but a key may arrive late while the terminal composes Hangul.",
        "",
        "Changing keys",
        "  s Settings ▸ Edit keys, or edit the file below. Saving applies it.",
        "  e.g. copy = ctrl-c, cmd-c     input.paste = ctrl-v, cmd-v",
        "  ⌘ keys work only if the terminal passes them (⌘V paste always works).",
        "  FILE",
        "",
        "Mouse",
        "  click                        move the cursor",
        "  click the path at the top    edit it in place: Enter goes there",
        "  double-click                 open",
        "  click ✓ column, Ctrl/⌥-click toggle check",
        "  ⇧-click                      check a range (⇧-click the same row again: uncheck)",
        "  right-click                  menu",
        "  wheel                        scroll",
        "  bottom bar                   click a shortcut to run it",
        "",
        "  If the terminal uses ⌥/⇧-click for text selection, mpp does not get it;",
        "  click the ✓ column or Ctrl-click instead.",
    ];
    const JA: &[&str] = &[
        "  1 文字のコマンドは英字入力で使ってください。日本語入力 (IME) がオンだと",
        "  キーが変換に使われ、mpp に届きません。",
        "",
        "キーの変更",
        "  s 設定 ▸ キーを編集、または下のファイルを直接編集します。保存するとすぐ適用されます。",
        "  例) copy = ctrl-c, cmd-c     input.paste = ctrl-v, cmd-v",
        "  ⌘キーはターミナルが渡す場合のみ使えます (⌘V の貼り付けはどこでも使えます)。",
        "  FILE",
        "",
        "マウス",
        "  クリック                     カーソル移動",
        "  ペイン上部のパスをクリック   その場でパスを編集: Enter で移動",
        "  ダブルクリック               開く",
        "  ✓ 列をクリック、Ctrl/⌥クリック チェックの切り替え",
        "  ⇧クリック                    カーソルから範囲をチェック (同じ行を再度⇧クリックで解除)",
        "  右クリック                   メニュー",
        "  ホイール                     スクロール",
        "  下部のショートカット         クリックでも実行",
        "",
        "  ターミナルが ⌥/⇧クリックをテキスト選択に使う場合、mpp には届きません。",
        "  その場合は ✓ 列のクリックか Ctrl クリックを使ってください。",
    ];
    const ZH: &[&str] = &[
        "  单键命令请在英文输入状态下使用。中文输入法开启时，",
        "  按键会被输入法用于组字，不会传给 mpp。",
        "",
        "更改快捷键",
        "  s 设置 ▸ 编辑快捷键，或直接编辑下面的文件。保存后立即生效。",
        "  例：copy = ctrl-c, cmd-c     input.paste = ctrl-v, cmd-v",
        "  ⌘ 键只有在终端传递时才有效（⌘V 粘贴始终可用）。",
        "  FILE",
        "",
        "鼠标",
        "  单击                         移动光标",
        "  单击窗格顶部的路径           就地编辑路径：Enter 前往",
        "  双击                         打开",
        "  单击 ✓ 列、Ctrl/⌥单击        切换勾选",
        "  ⇧单击                        从光标起勾选范围（再次⇧单击同一行取消）",
        "  右键单击                     菜单",
        "  滚轮                         滚动",
        "  底部快捷键                   单击也可执行",
        "",
        "  如果终端将 ⌥/⇧单击用于选择文本，mpp 将收不到；",
        "  此时请单击 ✓ 列或使用 Ctrl 单击。",
    ];
    let file = crate::keymap::path().map(|p| p.display().to_string()).unwrap_or_default();
    let lines = match lang() {
        Lang::En => EN,
        Lang::Ko => KO,
        Lang::Ja => JA,
        Lang::Zh => ZH,
    };
    lines.join("\n").replace("FILE", &file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preferred_language() {
        assert_eq!(Lang::from_preferred(["ko-KR", "en-US"].into_iter()), Lang::Ko);
        assert_eq!(Lang::from_preferred(["en-US", "ko-KR"].into_iter()), Lang::En);
        assert_eq!(Lang::from_preferred(["ja-JP"].into_iter()), Lang::Ja);
        assert_eq!(Lang::from_preferred(["zh-Hans-CN"].into_iter()), Lang::Zh);
        assert_eq!(Lang::from_preferred(["fr-FR", "ja-JP"].into_iter()), Lang::Ja);
        assert_eq!(Lang::from_preferred(["fr-FR"].into_iter()), Lang::En);
        assert_eq!(Lang::from_preferred(std::iter::empty()), Lang::En);
        assert_eq!(Lang::from_tag("ko_KR.UTF-8"), Some(Lang::Ko));
        assert_eq!(Lang::from_tag("zh_CN.UTF-8"), Some(Lang::Zh));
        assert_eq!(Lang::from_tag("C.UTF-8"), None);
        assert_eq!(Lang::from_code("ja"), Some(Lang::Ja));
    }

    #[test]
    fn report_in_every_language() {
        let r = mpp_fs::Report::default();
        let v: Verb = ("복사", "Copied", "コピー", "复制");
        set_lang(Lang::En);
        assert_eq!(report_summary(&r, v), "Copied 0 of 0");
        set_lang(Lang::Ko);
        assert_eq!(report_summary(&r, v), "0개 중 0개 복사 완료");
        set_lang(Lang::Ja);
        assert_eq!(report_summary(&r, v), "0 件中 0 件をコピー");
        set_lang(Lang::Zh);
        assert_eq!(report_summary(&r, v), "已复制 0/0 项");
        set_lang(Lang::En);
    }
}
