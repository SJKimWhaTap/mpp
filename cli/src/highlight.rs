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

//! Syntax highlighting for the viewer.
//!
//! Grammars are Sublime Text syntaxes run by syntect: the ~200 that `bat`
//! ships (two-face: C, Java, Python, Go, Rust, XML, YAML, JSON, INI/conf,
//! properties, shell, SQL, Markdown, Dockerfile, logs...) plus the VIRCA
//! ActionBook (.book .act), ActionFlow (.flow) and ActionPage (.page
//! .actdoc) grammars in `cli/syntaxes`. Colors follow vim's highlight groups
//! (Comment, String, Number, Statement, Type, Function, PreProc...) in the
//! 256-color palette, so they work in every terminal mpp supports.

use std::collections::HashMap;
use std::path::Path;
use std::sync::OnceLock;

use ratatui::style::{Color, Modifier, Style};
use syntect::parsing::{ParseState, Scope, ScopeStack, SyntaxDefinition, SyntaxReference, SyntaxSet, SyntaxSetBuilder};

struct Sets {
    /// bat's syntaxes (two-face).
    base: SyntaxSet,
    /// VIRCA ActionBook / ActionFlow / ActionPage. A set of its own, so the
    /// big set is never rebuilt; ActionPage embeds ActionBook from here.
    virca: SyntaxSet,
}

const VIRCA: [(&str, &str); 3] = [
    ("ActionBook", include_str!("../syntaxes/ActionBook.sublime-syntax")),
    ("ActionFlow", include_str!("../syntaxes/ActionFlow.sublime-syntax")),
    ("ActionPage", include_str!("../syntaxes/ActionPage.sublime-syntax")),
];

fn sets() -> &'static Sets {
    static SETS: OnceLock<Sets> = OnceLock::new();
    SETS.get_or_init(|| {
        let mut b = SyntaxSetBuilder::new();
        for (name, src) in VIRCA {
            // The grammars are part of the build and tested; a broken one is
            // left out rather than taking the viewer down.
            if let Ok(d) = SyntaxDefinition::load_from_str(src, true, Some(name)) {
                b.add(d);
            }
        }
        Sets { base: two_face::syntax::extra_newlines(), virca: b.build() }
    })
}

/// The grammar for a file: by its name (Dockerfile, Makefile, .bashrc), its
/// extension, then its first line (#!/bin/sh, <?xml).
fn syntax_for(path: &Path, first_line: &str) -> Option<(&'static SyntaxSet, &'static SyntaxReference)> {
    let s = sets();
    let name = path.file_name()?.to_string_lossy().to_string();
    let lower = name.to_ascii_lowercase();
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let base = |n: &str| s.base.find_syntax_by_name(n).map(|r| (&s.base, r));
    if let Some(r) = s.virca.find_syntax_by_extension(&ext) {
        return Some((&s.virca, r));
    }
    // Where bat's choice is surprising: every .conf is not nginx, and most
    // .h files are C.
    let special = match ext.as_str() {
        "conf" | "cfg" | "cnf" | "cf" if lower.contains("nginx") => base("nginx"),
        "conf" if lower.contains("httpd") || lower.contains("apache") => base("Apache Conf"),
        "conf" | "cfg" | "cnf" | "cf" => base("INI"),
        "h" => base("C"),
        _ => None,
    };
    special
        .or_else(|| s.base.find_syntax_by_extension(&name).map(|r| (&s.base, r)))
        .or_else(|| s.base.find_syntax_by_extension(&ext).map(|r| (&s.base, r)))
        .or_else(|| s.base.find_syntax_by_first_line(first_line).map(|r| (&s.base, r)))
        .filter(|(_, r)| r.name != "Plain Text")
}

// vim's highlight groups, as 256-color styles.
const COMMENT: Style = Style::new().fg(Color::Indexed(245)).add_modifier(Modifier::ITALIC);
const STRING: Style = Style::new().fg(Color::Indexed(150));
const ESCAPE: Style = Style::new().fg(Color::Indexed(209));
const NUMBER: Style = Style::new().fg(Color::Indexed(215));
const KEYWORD: Style = Style::new().fg(Color::Indexed(176));
const TYPE: Style = Style::new().fg(Color::Indexed(80));
const FUNCTION: Style = Style::new().fg(Color::Indexed(75));
const TAG: Style = Style::new().fg(Color::Indexed(75));
const KEY: Style = Style::new().fg(Color::Indexed(110));
const ATTR: Style = Style::new().fg(Color::Indexed(179));
const PREPROC: Style = Style::new().fg(Color::Indexed(170));
const OPERATOR: Style = Style::new().fg(Color::Indexed(248));
const SPECIAL_VAR: Style = Style::new().fg(Color::Indexed(203));
const PARAM: Style = Style::new().fg(Color::Indexed(223));
const HEADING: Style = Style::new().fg(Color::Indexed(75)).add_modifier(Modifier::BOLD);
const LINK: Style = Style::new().fg(Color::Indexed(110)).add_modifier(Modifier::UNDERLINED);
const LIST: Style = Style::new().fg(Color::Indexed(179));
const BOLD: Style = Style::new().add_modifier(Modifier::BOLD);
const ITALIC: Style = Style::new().add_modifier(Modifier::ITALIC);
const INSERTED: Style = Style::new().fg(Color::Indexed(114));
const DELETED: Style = Style::new().fg(Color::Indexed(203));
const CHANGED: Style = Style::new().fg(Color::Indexed(179));
const ERROR: Style = Style::new().fg(Color::Indexed(203)).add_modifier(Modifier::BOLD);
const WARNING: Style = Style::new().fg(Color::Indexed(221));
const INVALID: Style = Style::new().fg(Color::White).bg(Color::Red);

/// Scope prefixes and their style; the first match wins, so the more
/// specific come first. A scope matches a prefix on whole atoms
/// (`keyword.operator` matches `keyword.operator.logical.c`).
const RULES: &[(&str, Style)] = &[
    ("comment", COMMENT),
    ("punctuation.definition.comment", COMMENT),
    ("string.other.link", LINK),
    ("markup.underline.link", LINK),
    ("constant.character.escape", ESCAPE),
    ("constant.other.placeholder", ESCAPE),
    ("string.regexp", ESCAPE),
    ("string", STRING),
    ("markup.raw", STRING),
    ("markup.inline.raw", STRING),
    ("constant.numeric", NUMBER),
    ("constant", NUMBER),
    ("support.constant", NUMBER),
    ("invalid", INVALID),
    ("markup.error", ERROR),
    ("markup.warning", WARNING),
    ("markup.heading", HEADING),
    ("entity.section", HEADING),
    ("entity.name.table", HEADING),
    ("entity.name.section", HEADING),
    ("meta.diff.range", HEADING),
    ("meta.diff.header", HEADING),
    ("markup.bold", BOLD),
    ("markup.italic", ITALIC),
    ("markup.quote", COMMENT),
    ("markup.list", LIST),
    ("punctuation.definition.list", LIST),
    ("markup.inserted", INSERTED),
    ("markup.deleted", DELETED),
    ("markup.changed", CHANGED),
    ("entity.name.tag.yaml", KEY),
    ("entity.name.tag.toml", KEY),
    ("keyword.name", KEY),
    ("entity.name.tag", TAG),
    ("entity.other.attribute-name", ATTR),
    ("keyword.operator", OPERATOR),
    ("keyword.other.documentation", ATTR),
    ("storage.type.annotation", ATTR),
    ("punctuation.definition.annotation", ATTR),
    ("variable.annotation", ATTR),
    ("keyword.other.import", PREPROC),
    ("keyword.control.import", PREPROC),
    ("keyword.control.directive", PREPROC),
    ("keyword.control.template", PREPROC),
    ("keyword.other.alert", PREPROC),
    ("meta.preprocessor", PREPROC),
    ("punctuation.section.embedded", PREPROC),
    ("support.type.property-name", KEY),
    ("entity.name.key", KEY),
    ("variable.other.key", KEY),
    ("keyword", KEYWORD),
    ("storage.modifier", KEYWORD),
    ("storage.type.function", KEYWORD),
    ("storage.type.class", KEYWORD),
    ("storage.type", TYPE),
    ("storage", KEYWORD),
    ("support.type", TYPE),
    ("support.class", TYPE),
    ("entity.name.type", TYPE),
    ("entity.name.class", TYPE),
    ("entity.name.struct", TYPE),
    ("entity.name.enum", TYPE),
    ("entity.name.namespace", TYPE),
    ("entity.other.inherited-class", TYPE),
    ("entity.name.function", FUNCTION),
    ("support.function", FUNCTION),
    ("variable.function", FUNCTION),
    ("entity.name", FUNCTION),
    ("variable.language", SPECIAL_VAR),
    ("variable.parameter", PARAM),
];

const fn c(n: u8) -> Style {
    Style::new().fg(Color::Indexed(n))
}

const fn cb(n: u8) -> Style {
    c(n).add_modifier(Modifier::BOLD)
}

/// VIRCA files use the colors of virca-syntax-vim (syntax/actionbook.vim,
/// syntax/actionpage.vim: `highlight actionbookBlock ctermfg=131 ...`), so a
/// file looks the same in mpp as in vim. Checked before RULES.
const VIRCA_RULES: &[(&str, Style)] = &[
    ("keyword.other.documentation", cb(137)), // actionbookDocTag
    ("comment", c(102).add_modifier(Modifier::ITALIC)), // actionbookComment, DocComment
    ("keyword.control.block", cb(131)),       // actionbookBlock: ACTION STEP ROLLBACK
    ("keyword.control.template", cb(168)),    // actionpageDelim: {% {%= %}
    ("keyword.control.directive", cb(168)),   // actionpageDirectiveDelim: {%@ %}
    ("punctuation.section.embedded", cb(168)),
    ("keyword.control", c(139)),              // actionbookControl: if else for in break
    ("keyword.other.import", c(67)),          // actionbookImport
    ("keyword.other.alert", cb(173)),         // actionpageAlert: [!WARNING]
    ("storage.type.annotation", cb(137)),     // actionpageDirectiveKey: @name
    ("storage.type", c(67)),                  // actionbookStorage: let
    ("variable.language", c(137)),            // actionbookLanguage: this parent
    ("constant.language.boolean", c(67)),     // actionbookBoolean
    ("constant.language.null", c(102)),       // actionbookNull
    ("support.function.builtin", c(108)),     // actionbookBuiltin
    ("support.function.page", cb(72)),        // actionpageFunction
    ("entity.name.function", c(179)),         // actionbookFunction, actionpageExcluded
    ("variable.parameter.step-option", c(173)), // actionbookStepOption
    ("constant.numeric", c(173)),             // actionbookNumber
    ("constant.character.escape", c(173)),    // actionbookEscape, actionpageEscape
    ("string", c(107)),                       // actionbookString, TextBlock
    ("markup.inline.raw", c(107)),
    ("markup.raw", c(107)),
    ("keyword.operator", c(247)),             // actionbookOperator
    ("punctuation.separator.table", c(246)),  // actionpageTableSep
    ("meta.separator", c(246)),
    ("punctuation", c(246)),                  // actionbookBracket
];

fn atom_prefix(scope: &str, prefix: &str) -> bool {
    scope.starts_with(prefix) && (scope.len() == prefix.len() || scope.as_bytes()[prefix.len()] == b'.')
}

/// The style of one scope by itself (None: no rule, look further out).
fn rule(scope: &str, virca: bool) -> Option<Style> {
    let own = if virca { VIRCA_RULES.iter().find(|(p, _)| atom_prefix(scope, p)) } else { None };
    own.or_else(|| RULES.iter().find(|(p, _)| atom_prefix(scope, p))).map(|(_, s)| *s)
}

/// mpp has a grammar for this file name (`.book`, `.ts`, `Dockerfile`...):
/// worth viewing as text even where the OS registers another type for it.
pub fn knows(path: &Path) -> bool {
    syntax_for(path, "").is_some()
}

/// Colors one file line by line, keeping the parser state between lines.
pub struct Highlighter {
    set: &'static SyntaxSet,
    state: ParseState,
    stack: ScopeStack,
    /// Per scope: its rule, and whether it marks a mapping key (JSON and
    /// YAML keys, whose innermost scope is a plain string).
    cache: HashMap<Scope, (Option<Style>, bool)>,
    pub name: &'static str,
    /// An ActionBook / ActionFlow / ActionPage file: vim's VIRCA colors.
    virca: bool,
}

impl Highlighter {
    pub fn for_file(path: &Path, first_line: &str) -> Option<Highlighter> {
        let (set, syntax) = syntax_for(path, first_line)?;
        let virca = std::ptr::eq(set, &sets().virca);
        Some(Highlighter { set, state: ParseState::new(syntax), stack: ScopeStack::new(), cache: HashMap::new(), name: &syntax.name, virca })
    }

    fn lookup(&mut self, scope: Scope) -> (Option<Style>, bool) {
        let virca = self.virca;
        *self.cache.entry(scope).or_insert_with(|| {
            let s = scope.build_string();
            (rule(&s, virca), atom_prefix(&s, "meta.mapping.key"))
        })
    }

    fn style(&mut self) -> Style {
        let scopes: Vec<Scope> = self.stack.as_slice().to_vec();
        let mut key = false;
        for &sc in &scopes {
            key |= self.lookup(sc).1;
        }
        for &sc in scopes.iter().rev() {
            match self.lookup(sc).0 {
                Some(s) if key && s == STRING => return KEY,
                Some(s) => return s,
                None => {}
            }
        }
        Style::new()
    }

    /// The styled byte ranges of one line (without its line break). None
    /// when the grammar fails: the caller stops highlighting the file.
    pub fn line(&mut self, text: &str) -> Option<Vec<(usize, usize, Style)>> {
        let mut with_nl = String::with_capacity(text.len() + 1);
        with_nl.push_str(text);
        with_nl.push('\n');
        let ops = self.state.parse_line(&with_nl, self.set).ok()?;
        let mut out = Vec::new();
        let mut at = 0;
        let mut style = self.style();
        for (pos, op) in ops {
            let pos = pos.min(text.len());
            if pos > at {
                out.push((at, pos, style));
                at = pos;
            }
            self.stack.apply(&op).ok()?;
            style = self.style();
        }
        if at < text.len() {
            out.push((at, text.len(), style));
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The style of `word` in `text`, colored as file `name`.
    fn style_of(name: &str, text: &str, word: &str) -> Style {
        let first = text.lines().next().unwrap_or("");
        let mut h = Highlighter::for_file(Path::new(name), first).unwrap_or_else(|| panic!("no syntax for {name}"));
        let mut base = 0;
        for line in text.lines() {
            let spans = h.line(line).unwrap();
            if let Some(i) = line.find(word) {
                return spans.iter().find(|(s, e, _)| *s <= i && i < *e).map(|r| r.2).unwrap();
            }
            base += line.len();
        }
        panic!("{word} not in {name} ({base})");
    }

    #[test]
    fn picks_a_grammar_by_name_extension_and_first_line() {
        let name = |f: &str, first: &str| Highlighter::for_file(Path::new(f), first).map(|h| h.name);
        assert_eq!(name("a.book", ""), Some("ActionBook"));
        assert_eq!(name("a.act", ""), Some("ActionBook"));
        assert_eq!(name("a.flow", ""), Some("ActionFlow"));
        assert_eq!(name("a.page", ""), Some("ActionPage"));
        assert_eq!(name("a.actdoc", ""), Some("ActionPage"));
        assert_eq!(name("pom.xml", ""), Some("XML"));
        assert_eq!(name("a.yml", ""), Some("YAML"));
        assert_eq!(name("a.java", ""), Some("Java"));
        assert_eq!(name("a.c", ""), Some("C"));
        assert_eq!(name("a.h", ""), Some("C"));
        assert_eq!(name("a.py", ""), Some("Python"));
        assert_eq!(name("app.properties", ""), Some("Java Properties"));
        assert_eq!(name("sysctl.conf", ""), Some("INI"));
        assert_eq!(name("nginx.conf", ""), Some("nginx"));
        assert_eq!(name("Dockerfile", ""), Some("Dockerfile"));
        assert_eq!(name("run", "#!/bin/bash"), Some("Bourne Again Shell (bash)"));
        assert_eq!(name("notes.txt", "hello"), None);
        assert_eq!(name("README", "hello"), None);
        assert!(knows(Path::new("x.book")) && knows(Path::new("x.ts")) && !knows(Path::new("x.bin")));
    }

    #[test]
    fn colors_follow_vim_groups() {
        // VIRCA: the colors of virca-syntax-vim.
        let book = "/** @name = demo */\nimport os_basic;\nACTION \"demo\" {\n  step \"s\" (timeout = 20) {\n    let t = len(\"x\"); // note\n    if t { my_fn(this); }\n  }\n}\n";
        assert_eq!(style_of("a.book", book, "ACTION"), cb(131));
        assert_eq!(style_of("a.book", book, "step"), cb(131));
        assert_eq!(style_of("a.book", book, "import"), c(67));
        assert_eq!(style_of("a.book", book, "@name"), cb(137));
        assert_eq!(style_of("a.book", book, "/**"), c(102).add_modifier(Modifier::ITALIC));
        assert_eq!(style_of("a.book", book, "\"demo\""), c(107));
        assert_eq!(style_of("a.book", book, "len"), c(108));
        assert_eq!(style_of("a.book", book, "my_fn"), c(179));
        assert_eq!(style_of("a.book", book, "20"), c(173));
        assert_eq!(style_of("a.book", book, "timeout"), c(173));
        assert_eq!(style_of("a.book", book, "let"), c(67));
        assert_eq!(style_of("a.book", book, "if"), c(139));
        assert_eq!(style_of("a.book", book, "this"), c(137));
        assert_eq!(style_of("a.book", book, "// note"), c(102).add_modifier(Modifier::ITALIC));
        assert_eq!(style_of("a.book", book, "= len("), c(247));
        assert_eq!(style_of("a.book", book, "{"), c(246));
        let page = "{%@\n  @name = demo\n%}\n# Title\n{% let s = \"x\"; report(1); %}\n| a | {%= table(rows) %} |\n";
        assert_eq!(style_of("a.page", page, "{%@"), cb(168));
        assert_eq!(style_of("a.page", page, "@name"), cb(137));
        assert_eq!(style_of("a.page", page, "Title"), HEADING);
        assert_eq!(style_of("a.page", page, "{% let"), cb(168));
        assert_eq!(style_of("a.page", page, "let"), c(67));
        assert_eq!(style_of("a.page", page, "report"), c(179));
        assert_eq!(style_of("a.page", page, "table"), cb(72));
        assert_eq!(style_of("a.flow", "STEP \"s\" { book_wait(h); handoff(1); }\n", "book_wait"), c(108));
        assert_eq!(style_of("a.flow", "STEP \"s\" { book_wait(h); handoff(1); }\n", "handoff"), c(179));
        assert_eq!(style_of("a.flow", "STEP \"s\" { book_wait(h); }\n", "STEP"), cb(131));
        // Languages
        let java = "import java.util.List;\npublic class A {\n  // c\n  int n = 42;\n  String s = \"x\";\n}\n";
        assert_eq!(style_of("A.java", java, "public"), KEYWORD);
        assert_eq!(style_of("A.java", java, "42"), NUMBER);
        assert_eq!(style_of("A.java", java, "\"x\""), STRING);
        assert_eq!(style_of("A.java", java, "// c"), COMMENT);
        let c = "#include <stdio.h>\nint main(void) { return 0; }\n";
        assert_eq!(style_of("a.c", c, "#include"), PREPROC);
        assert_eq!(style_of("a.c", c, "return"), KEYWORD);
        let py = "def f(x):\n    return \"s\"  # c\n";
        assert_eq!(style_of("a.py", py, "def"), KEYWORD);
        assert_eq!(style_of("a.py", py, "# c"), COMMENT);
        let xml = "<?xml version=\"1.0\"?>\n<project id=\"a\">\n  <!-- c -->\n</project>\n";
        assert_eq!(style_of("pom.xml", xml, "project"), TAG);
        assert_eq!(style_of("pom.xml", xml, "id"), ATTR);
        assert_eq!(style_of("pom.xml", xml, "<!-- c -->"), COMMENT);
        let yaml = "# c\nname: demo\nport: 8080\n";
        assert_eq!(style_of("a.yaml", yaml, "name"), KEY);
        assert_eq!(style_of("a.yaml", yaml, "8080"), NUMBER);
        assert_eq!(style_of("a.yaml", yaml, "# c"), COMMENT);
        let json = "{\"name\": \"demo\", \"n\": 1}\n";
        assert_eq!(style_of("a.json", json, "\"name\""), KEY);
        assert_eq!(style_of("a.json", json, "\"demo\""), STRING);
        let props = "# c\nserver.port=8080\n";
        assert_eq!(style_of("a.properties", props, "# c"), COMMENT);
        let ini = "[main]\n; c\nkey = value\n";
        assert_eq!(style_of("a.conf", ini, "; c"), COMMENT);
        assert_eq!(style_of("a.conf", ini, "main"), HEADING);
        assert_eq!(style_of("a.conf", ini, "key"), KEY);
        assert_eq!(style_of("a.properties", props, "server.port"), KEY);
        let toml = "[package]
name = \"mpp\"
";
        assert_eq!(style_of("Cargo.toml", toml, "package"), HEADING);
        assert_eq!(style_of("Cargo.toml", toml, "name"), KEY);
        let log = "2026-12-22 10:00:01 ERROR failed\n2026-12-22 10:00:02 WARN slow\n";
        assert_eq!(style_of("app.log", log, "ERROR"), ERROR);
        assert_eq!(style_of("app.log", log, "WARN"), WARNING);
    }

    #[test]
    fn every_virca_grammar_loads() {
        assert_eq!(sets().virca.syntaxes().len(), VIRCA.len());
    }
}


/// Writes THIRD-PARTY.md (the licenses of the bundled grammars) when
/// MPP_WRITE_THIRD_PARTY is set: `cargo test -p mpp third_party -- --ignored`.
#[cfg(test)]
mod third_party {
    #[test]
    #[ignore]
    fn third_party() {
        if std::env::var_os("MPP_WRITE_THIRD_PARTY").is_none() {
            return;
        }
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut md = String::from(
            "# Third-party notices\n\n\
             mpp's viewer colors text with [syntect](https://github.com/trishume/syntect) and the grammars that\n\
             [`bat`](https://github.com/sharkdp/bat) curates, packaged by\n\
             [two-face](https://github.com/CosmicHorrorDev/two-face), plus the VIRCA grammars.\n\
             This file is generated by `MPP_WRITE_THIRD_PARTY=1 cargo test -p mpp third_party -- --ignored`.\n\n\
             ## syntect (MIT)\n\n````text\n",
        );
        md += include_str!("../licenses/syntect-LICENSE.txt").trim_end();
        md += "\n````\n\n## two-face (MIT OR Apache-2.0)\n\n````text\n";
        md += include_str!("../licenses/two-face-LICENSE-MIT.txt").trim_end();
        md += "\n````\n\n## VIRCA syntax (Apache-2.0)\n\n`cli/syntaxes/ActionBook.sublime-syntax`, `ActionFlow.sublime-syntax`, `ActionPage.sublime-syntax`:\n\n````text\n";
        md += include_str!("../syntaxes/NOTICE").trim_end();
        md += "\n````\n\n## Grammars from bat\n\n";
        for l in two_face::acknowledgement::listing().for_syntaxes() {
            l.write_md(&mut md);
        }
        std::fs::write(root.join("THIRD-PARTY.md"), md).unwrap();
    }
}
