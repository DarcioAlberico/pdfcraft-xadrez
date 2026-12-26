//! The tool table: names, descriptions and JSON Schemas for every automation tool.
//!
//! Tool names use `[a-z_]` only (MCP clients reject dots). `command` links a tool to the
//! registry id it automates, so `command_list` can tell an agent which tool runs a menu command.

use serde_json::{Value, json};

use pdfcraft_engine::REDACT_PATTERNS;

use crate::ToolError;

#[derive(Clone, Debug)]
pub struct ToolDef {
    pub name: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    /// JSON Schema (draft 2020-12 subset) for the arguments object.
    pub input_schema: Value,
    /// Does not change any document or file.
    pub read_only: bool,
    /// May remove content or overwrite files.
    pub destructive: bool,
    /// The registry command this tool automates, if any.
    pub command: Option<&'static str>,
}

/// What a tool's `pieces` takes: installed, geometric, or a set PdfCraft ships by its id.
fn pieces_values() -> Vec<&'static str> {
    let shipped = pdfcraft_engine::chess::pdfcraft_chessvision::pieces::bundled::SETS.iter().map(|s| s.id);
    ["installed", "geometric"].into_iter().chain(shipped).collect()
}

fn doc() -> Value {
    json!({ "type": "integer", "minimum": 1, "description": "Document id from doc_open or doc_list." })
}

/// A PDF object reference as `[number, generation]`.
fn obj_ref() -> Value {
    json!({ "type": "array", "items": { "type": "integer", "minimum": 0 }, "minItems": 2, "maxItems": 2, "description": "[object number, generation]" })
}

fn pages(what: &str) -> Value {
    json!({ "type": "array", "items": { "type": "integer", "minimum": 1 }, "minItems": 1, "description": format!("1-based page numbers {what}.") })
}

/// The Search & Redact pattern ids, from the engine's registry, so the advertised schema cannot
/// drift from the patterns the runtime accepts.
fn pattern_enum() -> Value {
    json!({ "type": "string", "enum": REDACT_PATTERNS.iter().map(|p| p.id()).collect::<Vec<&str>>() })
}

fn path(what: &str) -> Value {
    json!({ "type": "array", "items": { "type": "integer", "minimum": 1 }, "description": format!("{what}: 1-based positions from the top level, e.g. [2, 1] = the first child of the second bookmark.") })
}

fn path_arg() -> Value {
    json!({ "type": "string", "description": "A file path (relative to --root when set)." })
}

fn point() -> Value {
    json!({ "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2, "description": "[x, y] in points from the top-left of the displayed page." })
}

fn measure_points() -> Value {
    json!({"type":"array","items":point(),"minItems":1,"maxItems":2048})
}
fn measure_schema() -> Value {
    schema(
        json!({"doc":doc(),"page":{"type":"integer","minimum":1},"points":measure_points(),"label":{"type":"string","maxLength":512},"author":{"type":"string","maxLength":512}}),
        &["doc", "page", "points"],
    )
}

fn color() -> Value {
    json!({ "type": "string", "description": "#RRGGBB or a name: yellow, red, orange, green, blue, purple, pink, black, gray, white." })
}

/// Properties that pick one comment: its `id` (from comment_list), or `page` + `index`.
fn comment_ref(mut extra: Value) -> Value {
    if let Some(props) = extra.as_object_mut() {
        props.insert("doc".into(), doc());
        props.insert(
            "id".into(),
            json!({ "type": "string", "description": "The comment's id (from comment_list). An id several comments share is refused: pass page and index." }),
        );
        props.insert("page".into(), json!({ "type": "integer", "minimum": 1, "description": "With `index`, instead of `id`." }));
        props.insert(
            "index".into(),
            json!({ "type": "integer", "minimum": 1, "description": "1-based position on the page, as comment_list reports." }),
        );
    }
    extra
}

fn models_dir() -> Value {
    json!({ "type": "string", "description": "A file path to the folder holding chess-pieces.onnx/.json (relative to --root when set). Default: PDFCRAFT_MODELS, then beside the executable." })
}

/// The arguments of `chess_detect` and, with `read`, `chess_read`.
fn chess_props(read: bool) -> Value {
    let mut props = json!({
        "doc": doc(),
        "pages": pages("to scan (default: all)"),
        "dpi": { "type": "number", "minimum": 72, "maximum": 600, "description": "Resolution pages are rendered at to find diagrams (default 220)." },
        "order": { "type": "string", "enum": ["column", "row"], "description": "Reading order of the diagrams on a page (default column)." },
        "max_per_page": { "type": "integer", "minimum": 1, "maximum": 64, "description": "Most diagrams kept per page, in reading order (default 64)." },
        "allow_unverified_fonts": { "type": "boolean", "description": "Also read chess fonts whose layout was not checked (default false)." },
    });
    if read && let Some(o) = props.as_object_mut() {
        o.insert("models_dir".into(), models_dir());
        o.insert(
            "max_read_dpi".into(),
            json!({ "type": "number", "minimum": 72, "maximum": 600, "description": "Highest resolution a page is rendered at again for reading, when a diagram (an embedded image) has finer detail than dpi (default 600)." }),
        );
    }
    props
}

/// `allow_encrypted` on a tool that reads pages: one description, as the cache's helper and the
/// cipher's both set it (plans A9-N5b and A9-G3c).
const ALLOW_ENCRYPTED_KEEP: &str = "Keep what an encrypted document teaches too, unencrypted (default false): with cache, its pages' readings (without it they are only taken from the cache); with keep_cipher, its cipher (without it, refused). Never a document that does not allow copying.";

/// The folder a tool that reads pages keeps their readings in and takes them from (plan A9-N5b).
fn insert_cache(props: &mut Value) {
    if let Some(o) = props.as_object_mut() {
        o.insert("cache".into(), json!({ "type": "string", "description": "A file path to a folder (relative to --root when set) to keep the pages' readings in and take them from: a page read before with the same settings and models (by what they are, not where) is not read again, across calls and processes; the app keeps its own in chess/reading of its data folder (chess_cache_status). Each entry holds its key and is checked when read: one that does not check out is set aside and its page read again. At most 512 MiB, the books used longest ago leaving first; nothing is kept while the disk has less than 1 GB free. Default: none, every page is read." }));
        o.insert("allow_encrypted".into(), json!({ "type": "boolean", "description": ALLOW_ENCRYPTED_KEEP }));
    }
}

/// The book's cipher kept per document (plan A9-G3c), for a tool that reads pages with chess OCR.
fn insert_cipher_store(props: &mut Value) {
    if let Some(o) = props.as_object_mut() {
        o.insert("cipher_kept".into(), json!({ "type": "boolean", "description": "Without cipher_in, start chess OCR from the book cipher kept for doc in cipher_store (default true): what earlier readings of the book proved its figurine font's symbols to be." }));
        o.insert("keep_cipher".into(), json!({ "type": "boolean", "description": "Keep the cipher these pages taught for doc in cipher_store, merged by page with what is kept there (default false). Refused for a document that does not allow copying, and for an encrypted one unless allow_encrypted. The reply's cipher.kept names the file." }));
        o.insert("cipher_store".into(), json!({ "type": "string", "description": "A file path to the folder of the books' ciphers, one file per document, <hash>.cipher.json (relative to --root when set). Default: the app's own (chess/cipher in its data folder, where the app keeps them); with --root or the automation roots it must be inside them, else none is read there and keeping is refused: give cipher_store." }));
        o.insert("allow_encrypted".into(), json!({ "type": "boolean", "description": ALLOW_ENCRYPTED_KEEP }));
    }
}

/// The diagram corrections a reading tool takes from the corrections folder (plan A8, P3a3).
fn insert_corrections(props: &mut Value) {
    if let Some(o) = props.as_object_mut() {
        o.insert("corrections".into(), json!({ "type": "boolean", "description": "Use the diagram corrections kept for doc in store (default true): a corrected diagram takes the position a person set, whatever it reads as now (chess_correction_set). The reply's corrections says which file was read (kept: how many), each applied (uid, page, index, kind, fen, read_fen: what it reads as now, diverged: the reading changed since it was corrected) and each unmatched (its page was read but its diagram was not found there, and why), with skipped, unreadable and set_aside as chess_correction_list says them. The store is only read: read access to it is enough, and a folder that is not there holds none." }));
        o.insert("store".into(), json!({ "type": "string", "description": "A file path to the corrections folder, one file per document (relative to --root when set). Default: the app's own corrections folder (chess/corrections in its data folder, where the app keeps them); with --root or the automation roots it must be inside them, else reading finds none (outside_root) and changing is refused: give store." }));
    }
}

/// The arguments of `chess_replace_diagram`: the diagram as `chess_detect` numbered it (and the
/// scan settings it used), the position and how to draw it.
fn chess_replace_props() -> Value {
    let mut props = chess_props(false);
    if let Some(o) = props.as_object_mut() {
        o.remove("pages");
        let extra = json!({
            "page": { "type": "integer", "minimum": 1, "description": "The diagram's page." },
            "index": { "type": "integer", "minimum": 1, "description": "The diagram's number on the page, as chess_detect or chess_read numbered it (with the same dpi, order, max_per_page and allow_unverified_fonts)." },
            "generation": { "type": "integer", "minimum": 0, "description": "The generation chess_detect or chess_read reported. Refused when the document changed since." },
            "fen": { "type": "string", "maxLength": 128, "description": "The position to draw, as a FEN (only its placement is drawn). Give fen or placement; with neither, the position kept for the diagram in store (chess_correction_set) is drawn." },
            "placement": { "type": "string", "maxLength": 100, "description": "The position to draw, as the first field of a FEN." },
            "models_dir": models_dir(),
            "keep_correction": { "type": "boolean", "description": "Keep the position drawn as the diagram's correction in store, with the page as it is after the drawing, as the app's Redraw in the PDF does (default false; needs fen or a kept correction, not placement)." },
            "store": { "type": "string", "description": "A file path to the corrections folder, one file per document (relative to --root when set). Default: the app's own corrections folder (chess/corrections in its data folder, where the app keeps them); with --root or the automation roots it must be inside them, else reading finds none (outside_root) and changing is refused: give store." },
            "allow_encrypted": { "type": "boolean", "description": "With keep_correction, keep it for an encrypted document, in the store unencrypted (default false: refused). Never for a document that does not allow copying." },
            "light": color(),
            "dark": color(),
            "border": { "type": "number", "minimum": 0, "maximum": 1, "description": "Frame width in square widths (default 0.04; 0 for none)." },
            "border_color": color(),
            "coordinates": { "type": "boolean", "description": "Print a-h and 1-8 around the board (default false)." },
            "flipped": { "type": "boolean", "description": "Draw from Black's side (default false)." },
            "pieces": { "type": "string", "enum": pieces_values(), "description": "installed (default): PDFCRAFT_CHESS_PIECES (a font or a folder of piece images), a diagram font in the fonts folder beside the executable, an installed Chess Merida or a pieces folder beside the executable, else plain geometric pieces; geometric: always the plain pieces; any other value is a set PdfCraft ships, by id (chessnut…)." },
            "board_theme": board_theme(),
            "drawings": { "type": "string", "maxLength": 2000, "description": "Arrows and rings to draw over the board, as PGN comment commands: [%cal Gb5c7,Rd1h5] for arrows, [%csl Re4] for rings, colours G, R, Y or B. The result describes them in words." },
            "dry_run": { "type": "boolean", "description": "Only say what would be done; change nothing (default false)." },
        });
        if let Value::Object(extra) = extra {
            o.extend(extra);
        }
    }
    props
}

/// The arguments of `chess_export_html` and `chess_export_epub`.
/// A board theme's id, for the squares of drawn diagrams (plan HC7).
fn board_theme() -> Value {
    let ids: Vec<&str> = pdfcraft_engine::chess::pdfcraft_chess::theme::THEMES.iter().map(|t| t.id).collect();
    json!({ "type": "string", "enum": ids, "description": "The squares' colours of the drawn diagrams, as a board theme (default brown, the boards' colours; book hatches the dark squares, as printed diagrams). Wood, marble and paper draw flat in their colours. light and dark, where taken, override it." })
}

fn chess_export_schema() -> Value {
    schema(
        {
            let mut props = chess_props(true);
            insert_cache(&mut props);
            insert_cipher_store(&mut props);
            if let Some(o) = props.as_object_mut() {
                o.insert("out".into(), json!({ "type": "string", "description": "The file to write." }));
                o.insert("overwrite".into(), json!({ "type": "boolean", "description": "Write an output even when it is the file of an open document or a file this call reads (default false: refused, so a book or its PGN is never replaced unasked). Two outputs of one call never share a file." }));
                o.insert("board_theme".into(), board_theme());
                o.insert(
                    "review_marks".into(),
                    json!({ "type": "boolean", "description": "HTML and EPUB: highlight what the reading flagged for review (default: on in HTML, off in EPUB, a book for readers)." }),
                );
                o.insert("diagram_px".into(), json!({ "type": "integer", "minimum": 32, "maximum": 2400, "description": "Word, RTF and Markdown: the diagram images' side in pixels. Left out, each format's own: 900 for RTF and Markdown (300 ppi at the 3 inches a diagram is set at), 432 for Word, whose PNG is the picture for readers that cannot draw the SVG beside it (144 ppi; Word 2016 and later draw the SVG)." }));
                o.insert(
                    "title".into(),
                    json!({ "type": "string", "maxLength": 200, "description": "The page title (default: the document's name)." }),
                );
                o.insert("lang".into(), json!({ "type": "string", "maxLength": 16, "description": "The piece letters' language in the PDF, as a BCP 47 tag. Default: chosen from the pages." }));
                o.insert("text_lang".into(), json!({ "type": "string", "maxLength": 35, "description": "The book's language, as a BCP 47 tag (pt-BR), in place of the one the reading decides (the PDF's /Lang, else what its prose says): the export's own language (html lang, dc:language, w:lang) and the one its diagrams and notes are said in, as the app's export dialog sets it (plan A9-X2). Default: the reading's." }));
                o.insert("descriptions".into(), json!({ "type": "string", "enum": ["letters", "words"], "description": "How the diagrams' text alternatives name the pieces: letters (default, Kg1) or words (king g1), which speech synthesisers say better." }));
                o.insert("ocr".into(), json!({ "type": "string", "enum": ["auto", "off", "all"], "description": "Chess OCR of the page image instead of the text layer: auto (default) on pages whose layer is poor or missing, or is another program's invisible OCR over a scan; off (a born-digital book: never, poor pages are listed in needs_ocr); or all pages (a scanned book). Needs the user's chess-glyphs model; the general OCR reads prose when its models are installed. ocr_pages says what it read." }));
                o.insert("cipher_in".into(), json!({ "type": "string", "description": "A book cipher saved by an earlier run (cipher_out), to start chess OCR from: what the book's figurine fonts or misreadings map to, learned on other pages." }));
                o.insert(
                    "cipher_out".into(),
                    json!({ "type": "string", "description": "Save the book cipher these pages taught (JSON), for later runs on the same book." }),
                );
                o.insert(
                    "diagrams".into(),
                    json!({ "type": "string", "enum": ["svg", "fen"], "description": "Diagrams as redrawn SVG boards (default) or as FEN text." }),
                );
                o.insert("figurines".into(), json!({ "type": "string", "enum": ["unicode", "letters", "printed"], "description": "Pieces in moves as Unicode figurines (default), letters, or as printed." }));
                o.insert("letters_lang".into(), json!({ "type": "string", "maxLength": 16, "description": "With figurines: letters, the language of the letters (default: lang, else en)." }));
                o.insert(
                    "links".into(),
                    json!({ "type": "boolean", "description": "A lichess link under each diagram that has one (default true)." }),
                );
                o.insert(
                    "link_text".into(),
                    json!({ "type": "string", "maxLength": 80, "description": "The links' text (default \"Analyze on lichess\")." }),
                );
                o.insert("pieces".into(), json!({ "type": "string", "enum": pieces_values(), "description": "installed (default): PDFCRAFT_CHESS_PIECES (a font or a folder of piece images), a diagram font in the fonts folder beside the executable, an installed Chess Merida or a pieces folder beside the executable, else geometric; geometric: always the plain pieces; any other value is a set PdfCraft ships, by id (chessnut…)." }));
                o.insert("reference_pgn".into(), json!({ "type": "string", "description": "The book's own PGN, at most 32 MiB and 4,096 games (relative to --root when set; without it, the one kept for doc, see reference). The pages read are linked to it as chess_document links them (plan A9-N2: one truth of the games for every export): a diagram it confirms shows its position, the moves are walked again from it, and in HTML and EPUB a move the reader could not play and the PGN did gets the PGN's position as data-fen, data-reference=\"recovered\", the PGN's move as data-reference-san and the class linked, its printed text and data-status the reader's. The reply's reference is chess_document's." }));
                o.insert("games_pgn".into(), json!({ "type": "string", "description": "The user's own games for the book (the document's games saved as PGN, at most 32 MiB; relative to --root when set): linked before the book's PGN, so they outrank it, and the reading comes last; the reply's games_reference says how they linked." }));
                insert_kept_reference(o);
            }
            insert_corrections(&mut props);
            props
        },
        &["doc", "out"],
    )
}

/// The PGN writers' options (plan A8 V4), by name.
fn pgn_style_props() -> [(&'static str, Value); 4] {
    [
        (
            "variations",
            json!({ "type": "string", "maxLength": 32, "description": "Which variations the PGN keeps: all (default), main (the main line alone) or depth:N (variations nested at most N deep: depth:1 keeps the main line's own variations)." }),
        ),
        (
            "comments",
            json!({ "type": "string", "enum": ["all", "none"], "description": "all (default) or none: no comments, nor the arrows and coloured squares written in them." }),
        ),
        ("nags", json!({ "type": "string", "enum": ["all", "none"], "description": "all (default) or none: no annotation glyphs ($1, $220…)." })),
        (
            "dialect",
            json!({ "type": "string", "enum": ["standard", "lichess", "chessbase"], "description": "The program the PGN is for (plan A9-F7): standard (default) writes every glyph as read, Black's own codes too ($37); lichess writes Black's code of a pair as White's ($37 as $36, $23 as $22, $133 as $132), the glyphs lichess does not know as their sign or name at the start of the move's comment ($245 as {⊥}, $220 or ChessBase's comment [#] as {Diagram}; $146 is kept), and the engine's value of evals_store as [%eval -1.50] instead of {Engine: …}; chessbase writes Black's codes as White's too and a diagram mark as ChessBase's comment {[#]} (ChessBase drops $37, $23, $133, $201, $220 and $221). A comment's commands ([%clk], [%eval], [%tqu]…) are written where they were read in every dialect." }),
        ),
    ]
}

/// [`chess_export_schema`] and the PGN's own options.
fn chess_export_pgn_schema() -> Value {
    let mut s = chess_export_schema();
    if let Some(props) = s.get_mut("properties").and_then(Value::as_object_mut) {
        // A PGN describes no diagram in words.
        props.remove("descriptions");
        for (name, prop) in pgn_style_props() {
            props.insert(name.into(), prop);
        }
        props.insert(
            "bom".into(),
            json!({ "type": "boolean", "description": "Start the file with a UTF-8 byte order mark, which some Windows programs need to read accents (default false: PGN is written without one)." }),
        );
        props.insert(
            "positions".into(),
            json!({ "type": "string", "enum": ["unused", "all", "none"], "description": "Which diagrams get a game of their own with no moves: unused (default) those no game starts from or reprints, all every legal one, none only the games." }),
        );
        props.insert(
            "evals_store".into(),
            json!({ "type": "string", "description": "The folder of the evaluations the app's engine kept (as chess_engine_review's, relative to --root when set; plan A9-N17a): with it, each move of the games read that the engine disagrees with (chess_engine_review's refuted, questioned and contradicted, by limits) gets the engine's comment after the book's, {Engine: −1.50/22; 2.d4 +0.50/22 (Stockfish 17)}: the value for White after the move and the depth, the engine's move instead, its name; the label in the book's language (Motor in Portuguese and Spanish). Not with the book's PGN's games, whose moves the reader did not play. The reply's engine_comments counts them and evals says what the store held." }),
        );
        props.insert(
            "limits".into(),
            json!({ "type": "object", "description": "With evals_store: what the book's signs are held to, as chess_engine_review's limits (decision D29's by default)." }),
        );
        props.insert(
            "reference_pgn".into(),
            json!({ "type": "string", "description": "The book's own PGN, at most 32 MiB (relative to --root when set; without it, the one kept for doc, see reference; without either, games_pgn's games are written so). With it the PGN written is that PGN's games, every line and glyph kept, with the book's text as comments: the text between a linked move and the next goes after the first (text before another game's first move, before it), figurines as letters, $220 on a move a diagram shows, a caption's \"Position after:\" cue left out (its other words kept), line labels kept. A move the reader played that the PGN does not have goes in as a variation commented \"only in the book\" in the book's language; each game the book discusses gets PdfPage, PdfPageLabel and SourceTitle from its first page. positions is not used. The reply's reference gives pgn, games, moves, commented, book_only, diagrams and linked (how the text linked to it: confirmed, recovered, conflict, absent)." }),
        );
    }
    s
}

/// [`chess_export_pgn_schema`] for the exercises alone (plan A9-N10): no positions, and the
/// book's PGN only links the pages.
fn chess_export_exercises_schema() -> Value {
    let mut s = chess_export_pgn_schema();
    if let Some(props) = s.get_mut("properties").and_then(Value::as_object_mut) {
        props.remove("positions");
        props.remove("evals_store");
        props.remove("limits");
        props.insert(
            "reference_pgn".into(),
            json!({ "type": "string", "description": "The book's own PGN, at most 32 MiB (relative to --root when set; without it, the one kept for doc, see reference): the pages read are linked to it first, so a diagram it confirms gives its solution the PGN's position. The PGN written is still the exercises alone." }),
        );
        // The dialect's description, and what ChessBase's says of the exercises (plan A9-N10c).
        if let Some(about) = props.get_mut("dialect").and_then(|d| d.get_mut("description")) {
            let said = about.as_str().unwrap_or_default();
            *about = json!(format!(
                "{said} For the exercises, chessbase also writes ChessBase's training question before the first move: [%tqu \"<language>\",\"<side to move and number>\",\"\",\"\",\"<first move, e.g. d1d8>\",\"\",10], except when the first move castles or promotes (training_left_out)."
            ));
        }
    }
    s
}

/// [`chess_export_schema`] for Anki's cards of the book's exercises (plan A9-N10b): the pictures
/// are always drawn (no diagrams, figurines, links or review marks), and the book's PGN only
/// links the pages.
fn chess_export_anki_schema() -> Value {
    let mut s = chess_export_schema();
    if let Some(props) = s.get_mut("properties").and_then(Value::as_object_mut) {
        for name in ["diagrams", "figurines", "letters_lang", "links", "link_text", "review_marks", "descriptions"] {
            props.remove(name);
        }
        props.insert(
            "diagram_px".into(),
            json!({ "type": "integer", "minimum": 32, "maximum": 2400, "description": "The pictures' side in pixels (left out: 900)." }),
        );
        props.insert(
            "reference_pgn".into(),
            json!({ "type": "string", "description": "The book's own PGN, at most 32 MiB (relative to --root when set; without it, the one kept for doc, see reference): the pages read are linked to it first, so a diagram it confirms gives its card the PGN's position." }),
        );
    }
    s
}

/// [`chess_export_schema`] for the exercises as a sheet to print (plan A9-N12a): a new PDF, its
/// boards drawn with the export's pieces and board theme.
fn chess_export_worksheet_schema() -> Value {
    let mut s = chess_export_schema();
    if let Some(props) = s.get_mut("properties").and_then(Value::as_object_mut) {
        for name in ["diagrams", "figurines", "letters_lang", "links", "link_text", "review_marks", "diagram_px", "cipher_out"] {
            props.remove(name);
        }
        props.insert(
            "per_page".into(),
            json!({ "type": "integer", "enum": [4, 6, 9], "description": "Diagrams a page: 4 (default, 2 × 2), 6 (2 × 3) or 9 (3 × 3)." }),
        );
        props.insert(
            "solutions".into(),
            json!({ "type": "boolean", "description": "The solutions at the end, in the order of the numbers (default true)." }),
        );
        props
            .insert("paper".into(), json!({ "type": "string", "enum": ["a4", "letter"], "description": "The pages' size: a4 (default) or letter." }));
        props.insert("caption_lang".into(), json!({ "type": "string", "maxLength": 16, "description": "The captions' and the key's language, as a BCP 47 tag (default: the book's, page by page)." }));
        props.insert("text_lang".into(), json!({ "type": "string", "maxLength": 35, "description": "The book's language, as a BCP 47 tag (pt-BR), in place of the one the reading decides (the PDF's /Lang, else what its prose says): the captions' and the key's unless caption_lang, and the sheet's /Lang. Default: the reading's." }));
        props.insert("title".into(), json!({ "type": "string", "maxLength": 200, "description": "The sheet's title, in its document properties (default: the document's name)." }));
        props.insert(
            "reference_pgn".into(),
            json!({ "type": "string", "description": "The book's own PGN, at most 32 MiB (relative to --root when set; without it, the one kept for doc, see reference): the pages read are linked to it first, so a diagram it confirms gives its exercise the PGN's position." }),
        );
    }
    s
}

/// The arguments of reading text: `lang`, `ocr` and `cipher_in`.
fn insert_text_reading(o: &mut serde_json::Map<String, Value>) {
    o.insert("lang".into(), json!({ "type": "string", "maxLength": 16, "description": "The piece letters' language as a BCP 47 tag (en, de, fr, es, pt, it, nl, ru, …). Default: chosen from the pages." }));
    o.insert("ocr".into(), json!({ "type": "string", "enum": ["auto", "off", "all"], "description": "Chess OCR of the page image instead of the text layer, as chess_document: auto (default), off (a born-digital book) or all (a scanned book)." }));
    o.insert(
        "cipher_in".into(),
        json!({ "type": "string", "description": "A book cipher saved by an earlier run (cipher_out of chess_document), to start chess OCR from." }),
    );
}

/// The book's PGN kept for the document, which a reading tool takes when it is not given
/// reference_pgn (plan "Carregar PGN do livro", R5).
fn insert_kept_reference(o: &mut serde_json::Map<String, Value>) {
    o.insert("reference".into(), json!({ "type": "boolean", "description": "Without reference_pgn, use the book's PGN kept for doc in reference_store (chess_reference_set), as reference_pgn would (default true). The reply's reference_kept says what the store had: file, kept, name (the PGN's file name), bytes, hash, at (seconds since 1970), games, moves, read_only (a file of a newer version), skipped (decisions that could not be read), unreadable (a file that could not be read, left as it is, and why), set_aside (null: reading never renames) and old_lock_only, and for chess_document decisions_found and decisions_unmatched (the choices made in the app on the pages read, found on their moves as read now, and those found on none, which are kept; plan A9-L1b); null when reference_pgn is given or reference is false. Read access to the folder is enough." }));
    o.insert("reference_store".into(), json!({ "type": "string", "description": "A file path to the folder of the books' PGNs, one file per document (relative to --root when set). Default: the app's own folder of the books' PGNs (chess/reference in its data folder, where the app keeps them); with --root or the automation roots it must be inside them, else reading finds none (outside_root) and changing is refused: give reference_store." }));
}

fn schema(props: Value, required: &[&str]) -> Value {
    json!({ "type": "object", "properties": props, "required": required, "additionalProperties": false })
}

/// The `language` argument of the recognize tools: one code, or a set joined by `+`.
fn ocr_language() -> Value {
    json!({ "type": "string", "description": "Document language (default en): one code, or up to 8 joined by + (en+fr) to read a page that mixes them. The engine must read every code of a set, or nothing is read; ocr_engines lists each engine's languages." })
}

/// The `engine` argument of the recognize tools: a built-in engine or an add-on's name.
fn ocr_engine() -> Value {
    json!({ "type": "string", "description": "Which engine reads the pages (default ocrs): ocrs, tesseract, auto (ocrs first and tesseract as the second engine, combined by strategy; only the engines that can run take part, and it reads the languages of its first engine), or the name of an OCR add-on (ocr_engines). A named add-on that is missing or cannot run is an error; no other engine reads in its place." })
}

/// The `model` argument of the recognize tools.
fn ocr_model() -> Value {
    json!({ "type": "string", "description": "An OCR add-on to read with, by name (ocr_engines). Only ocrs add-ons run in this build. With engine auto it reads first and the installed tesseract program second; the language codes must be ones the add-on states." })
}

struct T {
    name: &'static str,
    title: &'static str,
    description: &'static str,
    read_only: bool,
    destructive: bool,
    command: Option<&'static str>,
}

const fn t(name: &'static str, title: &'static str, description: &'static str) -> T {
    T { name, title, description, read_only: false, destructive: false, command: None }
}

impl T {
    const fn ro(mut self) -> Self {
        self.read_only = true;
        self
    }
    const fn destructive(mut self) -> Self {
        self.destructive = true;
        self
    }
    const fn cmd(mut self, id: &'static str) -> Self {
        self.command = Some(id);
        self
    }
    fn with(self, input_schema: Value) -> ToolDef {
        ToolDef {
            name: self.name,
            title: self.title,
            description: self.description,
            input_schema,
            read_only: self.read_only,
            destructive: self.destructive,
            command: self.command,
        }
    }
}

/// Every tool, in a stable order.
pub fn tools() -> Vec<ToolDef> {
    let save_out = json!({ "type": "string", "description": "File to write. Omit to open the result as a new unsaved document instead." });
    let open = json!({ "type": "boolean", "description": "Also open the result as a new document (default: only when out is omitted)." });
    vec![
        t("doc_bates_multi", "Add Bates numbering across files", "Apply one consecutive Bates sequence to an ordered list of PDFs. Each file entry has input and output paths and an optional open or permissions password. The operation first validates every input/output and computes inclusive numeric intervals; dry_run returns that allocation without writing. Existing output files are never replaced. On application, files that cannot be edited or saved are reported individually and later files continue.")
            .destructive()
            .with(schema(json!({
                "files": {"type":"array","minItems":1,"maxItems":1000,"description":"PDFs in Bates sequence order.","items":{"type":"object","properties":{"input":{"type":"string","minLength":1,"description":"Input PDF path."},"output":{"type":"string","minLength":1,"description":"New output PDF path; must not exist."},"password":{"type":"string","description":"Open or permissions password, if needed."}},"required":["input","output"],"additionalProperties":false}},
                "start_number": {"type":"integer","minimum":1,"description":"First number in the sequence (default 1)."}, "digits": {"type":"integer","minimum":1,"maximum":12,"description":"Zero-padded number width (default 6)."},
                "prefix": {"type":"string","maxLength":128,"description":"Bates prefix, up to 128 characters; cannot contain # or >>."}, "suffix": {"type":"string","maxLength":128,"description":"Bates suffix, up to 128 characters; cannot contain # or >>."},
                "dry_run": {"type":"boolean","description":"Return each file's inclusive number interval without writing (default false). Output collisions are checked conservatively: Windows compares case-insensitively, while Unix preserves case, so case-sensitive Windows and case-insensitive Unix volumes can differ from normal runs."}
            }), &["files"])),
        t("doc_batch", "Process files and folders", "Run convert, ocr and/or optimize over files and folders, one file at a time. recursive defaults to false. Preserve paths relative to each selected folder inside out_dir; duplicate inputs run once. Skip unsupported files, links and the output subtree. Existing outputs receive numbered names and are never replaced. Continue after per-file errors unless stop_on_error is true. Return completed/failed/skipped counts and per-file results. Discovery is bounded to 10000 entries and 64 folder levels. Convert must be first; each step can appear once. OCR uses installed models. Optimize uses Reduce File Size settings, optionally overriding target ppi (threshold 1.5 times ppi; black-and-white images go to the larger of ppi and 300) and JPEG quality; a larger candidate keeps the original bytes, and a smaller one that does not reopen with its pages fails the file, publishing nothing for it. Sources and open documents are unchanged.")
            .with(schema(json!({
                "paths": {"type":"array","items":{"type":"string"},"minItems":1,"maxItems":1000},
                "out_dir": {"type":"string"},
                "steps": {"type":"array","items":{"type":"string","enum":["convert","ocr","optimize"]},"minItems":1,"maxItems":3,"uniqueItems":true},
                "recursive": {"type":"boolean"}, "stop_on_error": {"type":"boolean"}, "dry_run": {"type":"boolean"},
                "ppi": {"type":"number","minimum":9,"maximum":1600},
                "quality": {"type":"integer","minimum":1,"maximum":100},
                "dpi": {"type":"number","minimum":72,"maximum":600},
                "language": {"type":"string"}, "skip_text_pages": {"type":"boolean"}
            }), &["paths","out_dir","steps"])),
        t("doc_fix_hairlines", "Fix hairlines", "Print production: strokes narrower than narrower_than points on the page (after every transformation; zero-width lines always) are given width points, in page content and form XObjects; Type 3 glyphs and tiling patterns only when asked, changed in place wherever they are used. Both widths at most 10. Returns fixed (strokes), pages, and elsewhere (glyphs and patterns changed that something outside pages also uses); nothing to fix gives 0 and no edit.")
            .cmd("prepress.hairlines")
            .with(schema(
                json!({
                    "doc": doc(), "pages": pages("to fix (default all)"),
                    "narrower_than": { "type": "number", "minimum": 0, "description": "Points on the page (default 0.216)." },
                    "width": { "type": "number", "exclusiveMinimum": 0, "description": "Points on the page (default 0.72)." },
                    "type3": { "type": "boolean" }, "patterns": { "type": "boolean" },
                }),
                &["doc"],
            )),
        t("doc_rename_ink", "Rename ink", "Print production: every Separation and DeviceN colour space naming spot ink from names to instead, with the DeviceN colorant and mixing-hint entries and a page's separation info; each keeps its own alternate and tint transform. to may be a process ink or another spot; renaming onto an ink the file already names prints the two on one plate (merged), and alternates_differ says their alternate spaces differ. A DeviceN naming both is left as it is and counted in refused; if renaming would change an object it uses, the rename fails and nothing changes. Content streams aren't rewritten, so an inline image's own colour space keeps the old name. Process inks, All and None can't be renamed. Names are UTF-8 text, with # and two hex digits for any other byte and for # itself, as in a PDF name; at most 127 bytes once decoded. Returns the document summary with spaces, objects, refused, merged, alternates_differ and complete added; a rename that stopped at a limit or an unreadable object fails with no edit, and no space naming from gives 0 and no edit.")
            .with(schema(
                json!({
                    "doc": doc(),
                    "from": { "type": "string", "minLength": 1, "maxLength": 381, "description": "The spot ink to rename." },
                    "to": { "type": "string", "minLength": 1, "maxLength": 381, "description": "Its new name." },
                }),
                &["doc", "from", "to"],
            )),
        t("attachment_add", "Attach a file", "Attach the file at path to the document (document level, the Attachments panel; not a paper-clip comment on a page). name defaults to the file's name; the attachment's key, unique in the document, is returned. Undoable.")
            .cmd("edit.attach")
            .with(schema(json!({"doc": doc(), "path": {"type": "string"}, "name": {"type": "string"}, "description": {"type": "string"}}), &["doc", "path"])),
        t("attachment_delete", "Delete an attachment", "Remove the document-level attachment with this name (as doc_info lists it). Undoable.")
            .destructive()
            .with(schema(json!({"doc": doc(), "name": {"type": "string"}}), &["doc", "name"])),
        t("doc_convert_spots", "Convert spots to process", "Print production: the spot inks named in inks (default every spot ink) become the CMYK their own tint transforms give, across the whole document: colours set in page content, forms, comment and field appearances, images, Indexed lookup tables and axial and radial shadings (the shading's colour is resampled as 64 linear pieces). An ink name uses the PDF name spelling, #20 for a space; the process inks (Cyan, Magenta, Yellow, Black) and All and None are not spot inks. A space is converted only when every ink it names is chosen and its alternate is DeviceCMYK; anything else is left as it is and listed in refused with the reason (an RGB or Lab alternate, a DeviceN that also names an ink not chosen, a picture codec, a type 1 or 4 to 7 shading). The colour-space definitions stay in the file. Returns converted and its parts (paints, images, lookups, shadings, objects), refused, overprint_changed (the objects that paint a converted ink with overprint on: the spot left the process plates alone, the CMYK replaces them where it is nonzero, and where it is zero too under overprint mode 0) and notes (chosen inks no space names). Nothing to convert gives converted 0 and no edit. Undoable.")
            .with(schema(json!({"doc": doc(), "inks": {"type": "array", "items": {"type": "string"}, "description": "spot ink names to convert (default every spot ink)"}}), &["doc"])),
        t("doc_convert_colours", "Convert colours", "Print production: every colour operator in the pages' content and the artwork it draws rewritten in the target space (to: gray, rgb or cmyk) by the standard device formulas (device spaces, ICC by component count, Lab, Indexed, Separation and DeviceN tints; patterns, shadings and inline images stay). Not a prepress separation: no ICC profile and no output intent is used. Spot colours are converted, not kept: exact through a Type 2 tint, otherwise a gray of their darkness; /None stays. preserve_black (default true) keeps pure black as 100% K / gray 0; images (default true) re-encodes 8-bit gray and RGB pictures (JPEG stays JPEG, compressed again at quality 80; CMYK written lossless; soft masks kept), and leaves indexed, CMYK, masked and other pictures as they are; annotations also converts the pages' comment and field appearances. Returns how many colours and pictures changed on how many pages, images_left (pictures not in the target that stayed), and loses_conformance (the PDF/A level and output intents the file declared: it may no longer meet them, and still declares them; standards_remove_id takes that off). Undoable.")
            .cmd("prepress.convert_colors")
            .with(schema(
                json!({
                    "doc": doc(), "pages": pages("to convert (default all)"),
                    "to": { "type": "string", "enum": ["gray", "rgb", "cmyk"] },
                    "preserve_black": { "type": "boolean" }, "images": { "type": "boolean" }, "annotations": { "type": "boolean" },
                }),
                &["doc"],
            )),
        t("attachment_edit", "Edit an attachment description", "Change the description of a document attachment by its exact key from doc_info, or by a unique displayed name. An empty description clears it. The file and other attachment data are preserved. Undoable.")
            .with(schema(json!({"doc": doc(), "key": {"type": "string"}, "name": {"type": "string"}, "description": {"type": "string"}}), &["doc", "description"])),
        t("doc_open", "Open a PDF", "Open a PDF file and return its document id, page count, whether it can be edited, and whether doc_save without a path may write it back (save_in_place, with save_in_place_refused saying why not). A path that ends in open parameters, as help systems pass them (`manual.pdf#page=12`, `#nameddest=Intro` or `#Intro`), opens the file and reports its destination as link_open does; a path that names a file opens as it is. `warnings` lists the errors of the form's scripts on open, including the messages that they were stopped or turned off.")
            .cmd("file.open")
            .with(schema(json!({ "path": { "type": "string" }, "password": { "type": "string", "description": "User or owner password for encrypted files." } }), &["path"])),
        t("doc_list", "List open documents", "List the open documents with their ids, page counts and unsaved state.").ro().with(schema(json!({}), &[])),
        t("doc_info", "Inspect a document", "Metadata, page sizes and labels, page boxes for the pages listed in box_pages (media, crop, bleed, trim, art, normalized and clipped as displayed: `boxes` as points from the top-left of the displayed page, the same rect page_set_box takes; `boxes_user` in PDF user space), bookmarks, annotations, form fields, links, layers and the Layers panel's tree (layer_order), page transitions and display times, the destination it opens at, attachments (a size counted from the bytes when the file is stored uncompressed, and a declared_size when the size the file declares is not that; and, for a PDF portfolio, the one it presents first), fonts, security, repair notes, the objects that could not be read, and whether doc_save without a path may write it back (save_in_place, with save_in_place_refused saying why not).")
            .ro()
            .cmd("file.properties")
            .with(schema(json!({ "doc": doc(), "box_pages": pages("whose page boxes to list (none when omitted, so a long document's reply stays small)") }), &["doc"])),
        t("doc_close", "Close a document", "Close a document. Fails if it has unsaved changes unless discard_changes is true.")
            .cmd("file.close")
            .with(schema(json!({ "doc": doc(), "discard_changes": { "type": "boolean" } }), &["doc"])),
        t(
            "doc_save",
            "Save a document",
            "Save to its own file (an incremental update, which keeps signatures valid) or to a new path (a full rewrite). The write is atomic. `incremental` in the result says whether the bytes written start with the document's file as it was opened or last saved (the file at `path` is not read again to compare): a file whose damage was repaired on opening is rewritten in full on its first save, except a signed one saved with no changes, which keeps its bytes. flatten_fill_sign bakes Fill & Sign text, marks and signatures into the page first and removes those annotations; other comments and form fields stay. Omit it, or pass false, to leave them editable.",
        )
        .destructive()
        .cmd("file.save")
        .with(schema(
            json!({
                "doc": doc(),
                "path": { "type": "string", "description": "Save as this file. Omit to save in place." },
                "full": { "type": "boolean", "description": "Force a full rewrite (or, with false, an incremental update)." },
                "flatten_fill_sign": { "type": "boolean", "description": "Bake Fill & Sign marks into the page before writing. Default false." }
            }),
            &["doc"],
        )),
        t(
            "doc_rename",
            "Rename a document's file",
            "Rename the open document's file on disk, in its own folder; the document stays open with its undo history. The extension is kept (added back when left out). Refused, with the reason, when the document has unsaved changes (save first), has no file yet, the name is taken, the file is in use, or the name can't be a file name on Windows, macOS or Linux (no / \\ : * ? \" < > |, no device names such as CON, no trailing dot, at most 255 bytes, a full path within the system limit).",
        )
        .destructive()
        .with(schema(json!({ "doc": doc(), "name": { "type": "string", "description": "The new file name, with or without the extension." } }), &["doc", "name"])),
        t("doc_set_info", "Set document metadata", "Set a document information entry such as Title, Author, Subject or Keywords, or a custom property under any other name (no spaces, delimiters, / or #; at most 127 bytes; doc_info lists them under custom); an empty value removes it. When the file has XMP metadata, the matching XMP property (dc:title, dc:creator, dc:description, pdf:Keywords, xmp:CreatorTool, pdf:Producer) is changed too, so viewers that read XMP first show the new value, and a custom property is kept there as pdfx:<name> when its name can be an XML name (in a PDF/A file only one already there is changed). Undoable.")
            .with(schema(json!({ "doc": doc(), "key": { "type": "string" }, "value": { "type": "string" } }), &["doc", "key", "value"])),
        t("page_render", "Render a page", "Render one page to a PNG image (default 96 dpi, at most 600). When the picture is incomplete or approximate (content cut at the page's safety budget, a picture left out because its JBIG2 mask is past a decoder limit, a colour painted in a fallback colour), a JSON part follows the image: { page, warnings: [sentence, ...] }.")
            .ro()
            .with(schema(json!({ "doc": doc(), "page": { "type": "integer", "minimum": 1 }, "dpi": { "type": "number", "minimum": 1, "maximum": 600 },
                "hide_text_block": { "type": "integer", "minimum": 1, "description": "Render an inline editor background without this paragraph (number from text_paragraphs, resolved as text_edit does: refused once an edit merged that paragraph into a neighbour). Does not modify the document." },
                "hide_added_text": { "type": "integer", "minimum": 1, "description": "Render a retyping background without this added text item (added index from object_list). Mutually exclusive with hide_text_block. Does not modify the document." }
            }), &["doc", "page"])),
        t("model_render", "Render a 3D model", "Draw a page's 3D model (a 3D annotation's PRC stream) to a PNG, framed to fill the image, with headlight shading on a white background. model is its 1-based position among the page's 3D models (default 1). direction is the view direction [x, y, z] from the eye towards the model (default [-1, 1, -1]); Z is up unless the view looks along Z. orbit, in place of direction, frames the model as a viewer's orbit control does (the same size from every side) and applies, in order: view (iso, front, right, top or back; default iso) about up (+x, +y, +z, -x, -y or -z; default +z) with the Front view looking along front (an axis perpendicular to up; default +y, or -z when y is up), then turn [yaw, pitch] in degrees (pitch looks down and stops just short of the up axis), then zoom (a factor, the result held within 0.05 to 50) about the picture point zoom_at [right, up] in picture heights from the centre (default the centre), then pan [right, up] in model radii (it moves the target, so the model moves the other way). perspective defaults to true. U3D models can't be drawn yet and give an error. Does not modify the document.")
            .ro()
            .with(schema(json!({ "doc": doc(), "page": { "type": "integer", "minimum": 1 }, "model": { "type": "integer", "minimum": 1 },
                "width": { "type": "integer", "minimum": 1, "maximum": 4096 }, "height": { "type": "integer", "minimum": 1, "maximum": 4096 },
                "direction": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3, "description": "The view direction from the eye towards the model (default [-1, 1, -1]). Mutually exclusive with orbit." },
                "perspective": { "type": "boolean" },
                "orbit": { "type": "object", "description": "A viewer's orbit moves, applied in the order of these keys; all optional. Mutually exclusive with direction.", "properties": {
                    "view": { "type": "string", "enum": ["iso", "front", "right", "top", "back"], "description": "The view to start from (default iso)." },
                    "up": { "type": "string", "enum": ["+x", "+y", "+z", "-x", "-y", "-z"], "description": "The model axis that appears upward (default +z)." },
                    "front": { "type": "string", "enum": ["+x", "+y", "+z", "-x", "-y", "-z"], "description": "The axis the Front view looks along, perpendicular to up (default +y, or -z when y is up)." },
                    "turn": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2, "description": "[yaw, pitch] in degrees, pitch looking down (default [0, 0])." },
                    "zoom": { "type": "number", "exclusiveMinimum": 0, "description": "A factor on the fitted view (default 1); the result is held within 0.05 to 50." },
                    "zoom_at": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2, "description": "The picture point the zoom keeps still, [right, up] in picture heights from the centre (default [0, 0]). Requires zoom." },
                    "pan": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2, "description": "Moves the target [right, up] in model radii, so the model moves the other way (default [0, 0]); each held within 1000." }
                }, "additionalProperties": false }
            }), &["doc", "page"])),
        t("object_list", "List editable objects", "List existing paragraphs, Image/Form artwork and added content once, with source kind/index references, displayed rectangles and document generation. Indexes change when content changes; use generation in object_move to reject stale references.")
            .ro().with(schema(json!({"doc":doc(),"page":{"type":"integer","minimum":1}}), &["doc","page"])),
        t("object_delete", "Delete objects", "Edit text & images ▸ Delete: remove 1–1000 mixed references from object_list together. A paragraph's lines are taken out of their text with the text around them in place, an image's or Form's drawing is removed, added content goes with its stream. Success is one undo step; a bad or stale reference (generation) refuses the whole deletion.")
            .destructive()
            .with(schema(json!({"doc":doc(),"page":{"type":"integer","minimum":1},
                "objects":{"type":"array","minItems":1,"maxItems":1000,"uniqueItems":true,"items":{
                    "type":"object","properties":{"kind":{"type":"string","enum":["added","text","image"]},"index":{"type":"integer","minimum":1}},"required":["kind","index"],"additionalProperties":false}},
                "generation":{"type":"integer","minimum":0}}), &["doc","page","objects"])),
        t("object_move", "Move objects together", "Atomically translate 1–1000 mixed references from object_list (or with all: true every object on the page) by [dx, dy] in displayed points (right/down). Preserves glyph codes, fonts, image data and relative spacing; success is one undo step. Text used as a clipping path and vertical text are refused. A bad/stale reference refuses the entire move.")
            .with(schema(json!({"doc":doc(),"page":{"type":"integer","minimum":1},
                "objects":{"type":"array","minItems":1,"maxItems":1000,"uniqueItems":true,"items":{
                    "type":"object","properties":{"kind":{"type":"string","enum":["added","text","image"]},"index":{"type":"integer","minimum":1}},"required":["kind","index"],"additionalProperties":false}},
                "all":{"type":"boolean","description":"Every object on the page, instead of objects."},
                "offset":{"type":"array","items":{"type":"number"},"minItems":2,"maxItems":2},
                "generation":{"type":"integer","minimum":0,"description":"Use generation returned by object_list to reject a stale selection."}}), &["doc","page","offset"])),
        t("object_copy", "Copy or cut objects together", "Edit ▸ Copy (cut: Cut) of 1–1000 mixed references from object_list, or with all: true every object on the page, as ⌘A then ⌘C select and copy them in Edit a PDF. The copy keeps their content operators and every resource they use (fonts, images, ExtGStates, colour spaces, patterns, shadings) and is kept for object_paste into any open document, also after this one changes or closes. cut then deletes them as one undo step. Refused when the document doesn't allow copying (cut: or changes), or when text used as a clipping path is drawn before them. Returns the count copied and their text.")
            .with(schema(json!({"doc":doc(),"page":{"type":"integer","minimum":1},
                "objects":{"type":"array","minItems":1,"maxItems":1000,"uniqueItems":true,"items":{
                    "type":"object","properties":{"kind":{"type":"string","enum":["added","text","image"]},"index":{"type":"integer","minimum":1}},"required":["kind","index"],"additionalProperties":false}},
                "all":{"type":"boolean","description":"Every object on the page, instead of objects."},
                "cut":{"type":"boolean","description":"Delete them after copying (one undo step)."},
                "generation":{"type":"integer","minimum":0,"description":"Use generation returned by object_list to reject a stale selection."}}), &["doc","page"])),
        t("object_paste", "Paste copied objects", "Edit ▸ Paste of what object_copy copied, onto page of doc as page content that draws the same: where it was, or on the page it came from 18 points down and to the right, and 18 more for each further paste onto the same page; centred when that would leave it off the page. Resources join the page's under names that don't clash; into another document the fonts, images and other objects they use are copied (each once, sharing what is there; refused past 20,000 objects or 256 MB). Pasted content is untagged and in no layer. One undo step.")
            .with(schema(json!({"doc":doc(),"page":{"type":"integer","minimum":1}}), &["doc","page"])),
        t("text_word_count", "Word count", "Count Unicode words and characters on selected pages (default all), with totals and per-page counts. Table/code exclusions use PDF structure tags, not visual guesses; unclassified text is retained. Image exclusion removes Figure-tagged and invisible/OCR text. Does not run OCR. Copy permission is required. Fails rather than returning a partial total when a page cannot be read.")
            .ro()
            .cmd("file.word_count")
            .with(schema(json!({ "doc": doc(), "pages": pages("to count (default: all)"),
                "exclude_tables": { "type": "boolean" }, "exclude_code": { "type": "boolean" }, "exclude_images": { "type": "boolean" }
            }), &["doc"])),
        t("text_extract", "Extract text", "Extract the text of some or all pages, in reading order. With rect, only the text inside that rectangle on each page, as Column select takes it: one row per visual line, side-by-side pieces (table cells) separated by a tab. With format \"html\", each page also carries html, the same text as Copy with formatting puts on the clipboard (paragraphs, bold, italic, size, colour and font family), and styles_incomplete when some styles had to be left out. With rect, the html is that text in line order, not split into the column's rows and cells. A page whose content was cut at the renderer's limits carries truncated: true; its text is incomplete. The HTML of one call is capped at 32 MiB in total; pages past the cap carry empty html with styles_incomplete. html_truncated is set when that cap is reached or when a page's own copy was cut at its span or size cap.")
            .ro()
            .cmd("edit.column_select")
            .with(schema(
                json!({
                    "doc": doc(), "pages": pages("to extract (default: all)"),
                    "rect": { "type": "array", "items": { "type": "number" }, "minItems": 4, "maxItems": 4, "description": "Column select: [x0, y0, x1, y1] in points from the top-left of the displayed page; a glyph counts when its centre is inside." },
                    "format": { "type": "string", "enum": ["text", "html"], "description": "text (default) or html: also return each page's text as formatted HTML." }
                }),
                &["doc"],
            )),
        t("text_find", "Find text", "Find a phrase (case-insensitive, whitespace-normalised) and return matches in page order with page and line rectangles in points (origin top-left). Reads growing batches, looking one match past the limit for a continuation. Failed pages do not discard readable matches: warnings contains up to 100 {page, error, error_truncated} entries (errors capped at 1024 UTF-8 bytes), warning_count counts failed pages, and warnings_truncated reports a capped list. complete is false after a page failure or when more matches exist; next is present when the match limit or the response text cap stops the search early. With stop_at_limit the search ends at the limit-th match instead of looking for one more, so a lone early match doesn't read the rest of the document.")
            .ro()
            .cmd("edit.find")
            .with(schema(json!({ "doc": doc(), "query": { "type": "string", "minLength": 1 }, "limit": { "type": "integer", "minimum": 1, "description": "Maximum matches (default 500). When another match exists, next holds start_page and skip to continue. complete is false for either additional matches or failed pages; an exhausted search with warnings has no next." },
                "start_page": { "type": "integer", "minimum": 1, "description": "Page to start searching from (default 1)." },
                "skip": { "type": "integer", "minimum": 0, "description": "Matches to pass over on start_page before returning any (default 0)." },
                "stop_at_limit": { "type": "boolean", "description": "Stop at the limit-th match without looking for another (default false). The answer then has stopped_at_limit; when true, complete is false and next is only where to resume, so following it may find nothing more." } }), &["doc", "query"])),
        t("text_replace", "Replace text", "Find and replace (Edit text ▸ Replace): each match of find, with the find bar's rules (whitespace-normalised; case-insensitive unless case_sensitive; whole_words: no letter or digit may adjoin a match), is rewritten inside its own paragraph, which keeps its fonts, sizes and colours and rewraps; the replacement takes the style of the run it lands in. A longer replacement is measured in the paragraph's fonts and is not shrunk or hyphenated: one row grows right to the page's margin, then wraps; several rows keep their width. New rows go below and nothing else moves, so they can overlap what follows, unreported; a word wider than the width overruns it. replace may be empty (deletes the match). all (default true) replaces every match on pages (default all) as one undo step; false only the first match the find bar shows (page text order; when no paragraph holds it nothing is replaced and it is reported as not_editable). Matches are left alone and counted in skipped_by when they span two paragraphs (spans_paragraphs), are invisible text over a scan (scanned_text), would need another font because the paragraph's own can't draw the new text (missing_glyphs), the paragraph can't be rewritten (refused, with refusals), or the page text holds them outside any editable paragraph, such as form fields, comments or text inside a form XObject (not_editable, counted when all). A page whose text can't be read is counted once as refused and named in refusals. Returns replaced, skipped, skipped_by, the 1-based pages changed and whether the document changed.")
            .cmd("edit.replace")
            .with(schema(
                json!({
                    "doc": doc(), "find": { "type": "string", "minLength": 1 }, "replace": { "type": "string" },
                    "pages": pages("to search (default: all)"),
                    "case_sensitive": { "type": "boolean" }, "whole_words": { "type": "boolean" },
                    "all": { "type": "boolean", "description": "Every match (default) or only the first." },
                }),
                &["doc", "find", "replace"],
            )),
        t("page_rotate", "Rotate pages", "Rotate pages by a multiple of 90 degrees (positive is clockwise): the listed pages (default all), filtered like Acrobat's Rotate Pages by subset (all, even, odd page numbers) and orientation (all, landscape, portrait). Undoable.")
            .cmd("page.rotate")
            .with(schema(
                json!({
                    "doc": doc(), "pages": pages("to rotate (default: all)"), "degrees": { "type": "integer" },
                    "subset": { "type": "string", "enum": ["all", "even", "odd"] },
                    "orientation": { "type": "string", "enum": ["all", "landscape", "portrait"] },
                }),
                &["doc", "degrees"],
            )),
        t("page_enhance_camera", "Enhance camera image", "Straighten a photographed document (Scan & OCR ▸ Enhance ▸ Camera image): the part of the page inside the four corners (x1, y1, … x4, y4 in top-left-origin points, any order, a convex quadrilateral; when omitted, the document's edges are found automatically, or an error says they could not be) is warped to an upright rectangle that replaces what the page shows, at the page picture's own resolution (at most 600 dpi). mode is how it looks: original, colour (default), greyscale or bw (black and white, stored losslessly). level (0–100, default 0) then cleans the photo up: even lighting so the paper turns white (casts, shadows, dark edges), more contrast, and from 60 no isolated specks; colour ink stays colour. For bw the level is the threshold (higher keeps fainter strokes black). The page's comments, links and bookmarks stay. Undoable.")
            .cmd("ocr.enhance_camera")
            .with(schema(
                json!({
                    "doc": doc(),
                    "page": { "type": "integer", "minimum": 1 },
                    "corners": { "type": "array", "items": { "type": "number" }, "minItems": 8, "maxItems": 8 },
                    "level": { "type": "integer", "minimum": 0, "maximum": 100 },
                    "mode": { "type": "string", "enum": ["original", "colour", "greyscale", "bw"] },
                }),
                &["doc", "page"],
            )),
        t("page_enhance_scan", "Enhance scanned file", "Clean up scanned pages in place (Scan & OCR ▸ Enhance ▸ Scanned document). A page is a scan when its pictures cover at least half of it; the pictures covering at least a tenth of it are cleaned and written back into the same image objects at the same size and colour space (a JPEG stays a JPEG at quality 90, other grey/RGB images are stored losslessly, a 1-bit image stays 1-bit), so the page's invisible OCR text, comments, links and other content stay as they were, and an image drawn on several pages is cleaned once. level (0–100, default 50) is background removal: the paper's illumination is evened out so a grey, yellowed or unevenly lit background turns white, then the contrast is raised so faint strokes darken; colour ink stays colour. edge_shadows (default: on unless level is 0) lightens shadows along the scan's edges (book gutters, a copier's dark border). despeckle (default: from level 60) turns isolated dark specks white; it is the only change a 1-bit scan takes. Returns pages_cleaned (1-based), images (rewritten), not_scanned (pages that are no scan) and skipped ([{pages, name, reason}]: CMYK, indexed, JPEG 2000, JBIG2 or CCITT images, a scan drawn inside grouped Form artwork, broken data, or nothing to change). One undoable step; none when nothing changed.")
            .cmd("ocr.enhance")
            .with(schema(
                json!({
                    "doc": doc(),
                    "pages": pages("to clean up (default: all)"),
                    "level": { "type": "integer", "minimum": 0, "maximum": 100 },
                    "edge_shadows": { "type": "boolean" },
                    "despeckle": { "type": "boolean" },
                }),
                &["doc"],
            )),
        t("page_delete", "Delete pages", "Delete pages. Undoable until saved.")
            .destructive()
            .cmd("page.delete")
            .with(schema(json!({ "doc": doc(), "pages": pages("to delete") }), &["doc", "pages"])),
        t("page_move", "Move pages", "Move pages so the first of them lands at position `to` (1-based, counted before the move). Undoable.").with(schema(
            json!({ "doc": doc(), "pages": pages("to move"), "to": { "type": "integer", "minimum": 1 } }),
            &["doc", "pages", "to"],
        )),
        t("page_reverse", "Reverse pages", "Reverse the order of pages among the positions they occupy: the listed pages (at least two), or the whole document when pages is omitted. Undoable.")
            .cmd("page.reverse")
            .with(schema(json!({ "doc": doc(), "pages": pages("to reverse (default: all)") }), &["doc"])),
        t("page_insert_blank", "Insert a blank page", "Insert a blank page so it becomes page `at`. Size defaults to the neighbouring page. Undoable.")
            .cmd("page.insert_blank")
            .with(schema(
                json!({ "doc": doc(), "at": { "type": "integer", "minimum": 1 }, "width": { "type": "number", "description": "Points." }, "height": { "type": "number", "description": "Points." } }),
                &["doc", "at"],
            )),
        t("page_insert_file", "Insert pages from a file", "Insert pages of another PDF so the first becomes page `at`. Its bookmarks come along, collapsed under one bookmark named after the file, placed among the document's bookmarks where the pages went. Undoable.")
            .cmd("page.insert")
            .with(schema(json!({ "doc": doc(), "path": { "type": "string" }, "at": { "type": "integer", "minimum": 1 }, "pages": pages("of the source file (default: all)") }), &["doc", "path", "at"])),
        t("page_extract", "Extract pages", "Copy pages into a new PDF with their links, bookmarks, fields and layers. Give pages (1-based, preserving order and repeats) or range (physical pages in typed order, each once), not both, or subset by itself. At least one selector is required. subset all/odd/even filters by physical page number. separate: true writes each page as its own file into out_dir; delete: true removes the pages from this document afterwards (undoable) only when the extracted PDF is written or opened.")
            .cmd("page.extract")
            .with({
                // Top-level schema combinators are rejected by some MCP clients. Make the
                // selection contract explicit in the flat schema; page_extract enforces it.
                let mut input = schema(
                    json!({ "doc": doc(),
                        "pages": pages("to extract instead of range; preserves order and repeats"),
                        "range": { "type": "string", "minLength": 1, "maxLength": 16384, "description": "Physical page range in typed order, each page once. Use instead of pages." },
                        "subset": { "type": "string", "enum": ["all", "odd", "even"], "description": "Use alone or as a physical-page filter with pages or range. Required if neither is supplied." },
                        "out": save_out.clone(), "open": open.clone(), "separate": { "type": "boolean" }, "out_dir": { "type": "string" }, "delete": { "type": "boolean" } }),
                    &["doc"],
                );
                input["description"] = json!("At least one of pages, range or subset must be supplied. Use pages or range, not both; subset may be used alone or with either.");
                input
            }),
        t("doc_combine", "Combine files", "Combine files, in order, into one PDF (bookmarks are kept under one entry per file). Images (PNG, JPEG, TIFF, GIF, BMP, JPEG 2000), .txt files and Office documents (Word, Excel, PowerPoint, OpenDocument, RTF; through an installed LibreOffice) are made into PDFs first. pages optionally chooses each file's pages, in step with paths: a range such as \"1-3, 6\" or null for all pages. passwords, also in step with paths, opens encrypted files (the open password, or the permissions password where a file's security doesn't allow copying pages; null for none). The result is not encrypted. Passwords are never echoed back. groups, also in step with paths, splits a file around others: entries with the same number (they must name the same path) are one file, copied once, so it keeps one bookmark at its first page, its links and its form fields; null for a file of its own. A group uses its first entry's password. When two files' forms name the same field, field_conflicts says what happens: \"rename\" (the default) keeps the fields separate by renaming the later one (Text1 becomes Text1-1) and the result lists renamed_fields as [[old, new], …] — scripts that refer to the old name are not rewritten; \"merge\" makes them one field, as before.")
            .cmd("page.combine")
            .with(schema(
                json!({
                    "paths": { "type": "array", "items": { "type": "string" }, "minItems": 2 },
                    "pages": { "type": "array", "items": { "type": ["string", "null"] } },
                    "passwords": { "type": "array", "items": { "type": ["string", "null"] } },
                    "groups": { "type": "array", "items": { "type": ["integer", "null"], "minimum": 0 } },
                    "field_conflicts": { "type": "string", "enum": ["rename", "merge"] },

                    "out": save_out,
                    "open": open,
                }),
                &["paths"],
            )),
        t("doc_create_multiple", "Create PDF from multiple files", "Convert several files (PDFs, PNG/JPEG/JPEG 2000/TIFF/GIF/BMP images, .txt files, Office documents through an installed LibreOffice) to PDF in one run; page_size puts each image on a sheet of one size instead of a page as large as the image. mode \"combine\" (default) joins them, in order, into one PDF with a bookmark per file; pages optionally chooses each file's pages, in step with paths (a range such as \"1-3, 6\" or null). mode \"separate\" writes one PDF per file into out_dir (files that are already PDFs are skipped; existing files are never overwritten) and reports each file's result.")
            .cmd("create.multiple")
            .with(schema(
                json!({
                    "paths": { "type": "array", "items": { "type": "string" }, "minItems": 1 },
                    "mode": { "type": "string", "enum": ["combine", "separate"] },
                    "pages": { "type": "array", "items": { "type": ["string", "null"] } },
                    "out": save_out.clone(),
                    "open": open.clone(),
                    "out_dir": { "type": "string", "description": "Folder for mode \"separate\"." },
                    "page_size": { "type": ["string", "array"], "items": { "type": "number", "minimum": 3, "maximum": 14400 }, "minItems": 2, "maxItems": 2, "description": "For image files: put each image on a sheet of this size instead of a page as large as the image. A paper name (A4, Letter, Legal, Tabloid, A0-A6, ARCH A-E, ANSI C-E) or [width, height] in points, each between 3 and 14400 (the largest a PDF page may be); the image is scaled to fit and centred." },
                    "page_turn": { "type": "boolean", "description": "With page_size: turn the sheet to match each image's orientation, so a landscape photo gets a landscape page (default true)." },
                }),
                &["paths"],
            )),
        t("doc_split", "Split a document", "Split into several files written to out_dir: every N pages, before given pages, at top-level bookmarks (bookmarks: true; files named after them, repeated titles get -2, -3), or by file size (max_mb). Files are <name>-partK.pdf.")
            .cmd("page.split")
            .with(schema(
                json!({ "doc": doc(), "every": { "type": "integer", "minimum": 1 }, "before": pages("that start a new part"), "bookmarks": { "type": "boolean" }, "max_mb": { "type": "number", "exclusiveMinimum": 0 }, "out_dir": { "type": "string" } }),
                &["doc", "out_dir"],
            )),
        t(
            "bookmark_list",
            "List bookmarks",
            "The bookmarks in outline order, one page at a time: each with its path (1-based, as the other bookmark tools take it), title, target page and open state, its colour ([r, g, b], 0-1) and bold or italic style when it has them, and its children on the same page. next is the offset of the following page, or null at the end. Bookmarks nested deeper than 33 levels are not listed.",
        )
        .ro()
        .with(schema(
            json!({
                "doc": doc(),
                "offset": { "type": "integer", "minimum": 0, "description": "Where the page starts, counted from 0 (the previous page's next)" },
                "limit": { "type": "integer", "minimum": 1, "maximum": 1000, "description": "Bookmarks in the page (default 100)" }
            }),
            &["doc"],
        )),
        t(
            "bookmark_add",
            "Add a bookmark",
            "Add a bookmark that goes to a page, under a parent bookmark (or at the top level), at a position. It goes to the top of the page, or to a place on it: `top` and `left` are points from the top-left of the displayed page (like the destination bookmark_list reports), each optional, and a coordinate left out keeps the reader's position that way. The zoom is kept. Undoable.",
        )
        .with(schema(
            json!({
                "doc": doc(),
                "title": { "type": "string", "minLength": 1 },
                "page": { "type": "integer", "minimum": 1 },
                "parent": path("Parent bookmark (omit for the top level)"),
                "position": { "type": "integer", "minimum": 1, "description": "1-based position among the parent's children (default: last)." },
                "top": { "type": "number", "minimum": -1000000, "maximum": 1000000, "description": "Points from the top of the displayed page." },
                "left": { "type": "number", "minimum": -1000000, "maximum": 1000000, "description": "Points from the left of the displayed page." }
            }),
            &["doc", "title", "page"],
        )),
        t(
            "bookmark_export",
            "Export bookmarks",
            "The bookmark tree, or the subtree at path, as a list of nodes bookmark_import takes back unchanged. A node has title, page (1-based, null when it goes nowhere), open, and when set view ({type, values}: a destination type from ISO 32000-2 §12.3.2.2 Table 149 and its values in PDF user space, as the file stores them), color ([r, g, b], 0-1), bold, italic and children. truncated is true when bookmarks nested deeper than 33 levels were left out. With out, the tree is also written there as a JSON file {\"bookmarks\": [...]}, with \"truncated\": true when that is so; out is overwritten.",
        )
        .destructive()
        .with(schema(
            json!({ "doc": doc(), "path": path("The bookmark whose subtree to export (omit for the whole outline)"), "out": path_arg() }),
            &["doc"],
        )),
        t(
            "bookmark_import",
            "Import bookmarks",
            "Add a tree of bookmarks, as bookmark_export gives it (bookmarks) or as a JSON file it wrote (file), under a parent bookmark (or at the top level) at a position, or with replace in place of the whole outline. A bookmark whose page this document lacks is kept without a destination and listed in unmapped (1-based paths into the given tree). A view takes exactly its type's values (XYZ 3, FitR 4, FitH/FitV/FitBH/FitBV 1, Fit/FitB none). Give exactly one of bookmarks and file. A title may be empty but not missing; a key a node does not have is refused. Every node is checked before anything is written: at most 100000 bookmarks, nested at most 33 levels counting the parent's. truncated is true when the file says its export left bookmarks out. Undoable.",
        )
        .destructive()
        .with(schema(
            json!({
                "doc": doc(),
                "bookmarks": { "type": "array", "items": { "type": "object" }, "minItems": 1, "description": "Nodes as bookmark_export returns them." },
                "file": path_arg(),
                "parent": path("Parent bookmark (omit for the top level)"),
                "position": { "type": "integer", "minimum": 1, "description": "1-based position among the parent's children (default: last)." },
                "replace": { "type": "boolean", "description": "Replace the document's bookmarks instead of adding to them (default false; leave parent out)." }
            }),
            &["doc"],
        )),
        t(
            "bookmark_copy",
            "Copy bookmarks from another document",
            "Copy the bookmarks of document from (or the subtree at path) into doc, by page number: under a parent bookmark (or at the top level) at a position, or with replace in place of doc's outline. A bookmark whose page doc lacks is kept without a destination and listed in unmapped (1-based paths into the copied tree). truncated is true when bookmarks nested deeper than 33 levels were left out of the copy. Undoable.",
        )
        .destructive()
        .with(schema(
            json!({
                "doc": doc(),
                "from": { "type": "integer", "minimum": 1, "description": "Id of the document to copy from." },
                "path": path("The bookmark whose subtree to copy (omit for the whole outline)"),
                "parent": path("Parent bookmark in doc (omit for the top level)"),
                "position": { "type": "integer", "minimum": 1, "description": "1-based position among the parent's children (default: last)." },
                "replace": { "type": "boolean", "description": "Replace doc's bookmarks instead of adding to them (default false; leave parent out)." }
            }),
            &["doc", "from"],
        )),
        t("bookmark_rename", "Rename a bookmark", "Change a bookmark's title. Undoable.")
            .with(schema(json!({ "doc": doc(), "path": path("The bookmark"), "title": { "type": "string", "minLength": 1 } }), &["doc", "path", "title"])),
        t("bookmark_delete", "Delete a bookmark", "Delete a bookmark and the bookmarks under it. Undoable.")
            .destructive()
            .with(schema(json!({ "doc": doc(), "path": path("The bookmark") }), &["doc", "path"])),
        t("bookmark_move", "Move a bookmark", "Move a bookmark (with its children) under another parent, or within its level. Undoable.").with(schema(
            json!({ "doc": doc(), "path": path("The bookmark to move"), "parent": path("New parent (omit for the top level)"), "position": { "type": "integer", "minimum": 1, "description": "1-based position among the new parent's children, counted after the bookmark is removed (default: last)." } }),
            &["doc", "path"],
        )),
        t("bookmark_set_page", "Set a bookmark's page", "Point a bookmark at another page. Undoable.")
            .with(schema(json!({ "doc": doc(), "path": path("The bookmark"), "page": { "type": "integer", "minimum": 1 } }), &["doc", "path", "page"])),
        t(
            "bookmark_set_style",
            "Set a bookmark's style and colour",
            "Colour a bookmark's title and make it bold or italic (ISO 32000-2 §12.3.3: /C and /F), as bookmark_list reports them. Give any of color ([r, g, b], each 0-1; [0, 0, 0] is the default black), bold and italic; what is left out stays as it is. Undoable.",
        )
        .with(schema(
            json!({
                "doc": doc(),
                "path": path("The bookmark"),
                "color": { "type": "array", "items": { "type": "number", "minimum": 0, "maximum": 1 }, "minItems": 3, "maxItems": 3 },
                "bold": { "type": "boolean" },
                "italic": { "type": "boolean" }
            }),
            &["doc", "path"],
        )),
        t(
            "bookmark_from_structure",
            "New bookmarks from structure",
            "Make bookmarks from the document's tagged headings (H, H1-H6), nested by level under a new first bookmark titled \"Untitled\". Fails if the document has no tagged headings. Returns the first page of the bookmark tree (see bookmark_list). Undoable.",
        )
        .with(schema(json!({ "doc": doc() }), &["doc"])),
        t(
            "bookmark_suggest",
            "Suggest bookmarks",
            "Propose a bookmark tree for the whole document, for review: its tagged headings (H, H1-H6) when it has them (source \"structure\"), or else headings found from how its text looks (source \"layout\"): short blocks set larger than the body text, or bold where the body is not, levelled by size without skipping a level, a heading set on several lines as one bookmark that goes to its top; captions such as \"Figure 3\" are left out. Reads the first 5000 pages for a layout suggestion; pages_read counts the pages whose text was read. truncated is true when headings may be missing: the document has more pages, a page's text could not be read, there were more than 10000 headings (the first 10000 are given), or the structure tree nests or branches too far to read whole. Changes nothing: bookmarks is in bookmark_export's form, so edit titles, remove entries or move them into or out of a bookmark's children to change the nesting, then apply it with bookmark_import (with replace to drop the existing outline), one undoable step. headings counts the suggested bookmarks; note says what to try when there are none. Needs the document to allow copying, as its text is returned.",
        )
        .ro()
        .with(schema(json!({ "doc": doc() }), &["doc"])),
        t(
            "text_styles",
            "List text styles",
            "The styles the document's text is set in, the largest first: font (without its subset tag), the size it is shown at in points, bold, italic, how many lines and pages use it, and the first line in it as a sample. For choosing the styles bookmark_from_text_styles makes bookmarks from (headings are usually the larger, rarer styles). Reads the first 5000 pages.",
        )
        .ro()
        .with(schema(json!({ "doc": doc() }), &["doc"])),
        t(
            "bookmark_from_text_styles",
            "New bookmarks from text styles",
            "Make bookmarks from the lines set in chosen text styles, for documents whose headings are not tagged: levels lists one style per bookmark level ({font, size, bold, italic} as text_styles gives them; sizes within a quarter point match), the first level 1, the next nested under the bookmark before it, and so on. A heading set on several lines is one bookmark, and each goes to the top of its heading. They go under a new first bookmark titled \"Untitled\". Fails if no text is set in the styles. Returns the first page of the bookmark tree (see bookmark_list). Undoable.",
        )
        .with(schema(
            json!({
                "doc": doc(),
                "levels": {
                    "type": "array",
                    "minItems": 1,
                    "maxItems": 9,
                    "items": {
                        "type": "object",
                        "properties": {
                            "font": { "type": "string", "minLength": 1 },
                            "size": { "type": "number", "exclusiveMinimum": 0 },
                            "bold": { "type": "boolean" },
                            "italic": { "type": "boolean" }
                        },
                        "required": ["font", "size"]
                    }
                }
            }),
            &["doc", "levels"],
        )),
        t("page_number", "Number pages", "Label a range of pages (e.g. i, ii, iii for front matter, or A-1, A-2 for an appendix). Later pages keep their labels. Undoable.").with(schema(
            json!({
                "doc": doc(),
                "from": { "type": "integer", "minimum": 1 },
                "to": { "type": "integer", "minimum": 1 },
                "style": { "type": "string", "enum": ["decimal", "upper-roman", "lower-roman", "upper-alpha", "lower-alpha", "none"], "description": "Numbering style (default decimal; none = prefix only)." },
                "prefix": { "type": "string" },
                "start": { "type": "integer", "minimum": 1, "description": "Number of the first page in the range (default 1)." },
            }),
            &["doc", "from", "to"],
        )),
        t("form_fields", "List form fields", "Every interactive form field: name, type (text, checkbox, radio, combo, list, button, signature), value, options, page, rect (top-left-origin points) and rotation (0, 90, 180 or 270 degrees counterclockwise), read-only and required flags. A calculated field includes calculate: {op, fields} or {notation} as form_set_props takes them, or {script} for a custom Calculate script (set with form_set_script). Push buttons include caption (first widget's normal label) and captions [{widget, caption}] for all widgets (1-based). Radio groups include on_widgets, the 1-based numbers of the buttons that are on (buttons sharing an option tell apart only there). A check box whose widgets have different on states also lists them as options, and which one is checked (null when none). Combo and list boxes include selected: the 1-based positions in options of the selected ones, which tells apart options that share an export value.")
            .ro()
            .with(schema(json!({ "doc": doc() }), &["doc"])),
        t(
            "form_fill",
            "Fill in form fields",
            "Set several fields at once (one undo step). values maps field names (from form_fields) to: a string for text fields, combo boxes and radio groups (an option), true/false for check boxes (or one of a check box's options, to check that widget and clear the others), an array of strings for multi-select lists; {\"widget\": n} turns on button n (1-based) of a check box or radio group and never turns it off (to clear, use null for a radio group that allows it, false for a check box); of radio buttons sharing an option only that one is on unless the group has RadiosInUnison. A radio option is an export value as form_fields lists it in options; where one button's on-state name equals another button's export value, the export value wins, and an on-state name that no export value matches still selects its button. A radio option may also be a JSON number: a whole number names the option spelled as that integer (1, 1.0 and 1e0 all name \"1\"), any other number only an option spelled exactly as JSON prints it (1.5). A value that names no option is refused with the options listed. Appearances are regenerated so every viewer shows the values. Thai the field's font can't hold is drawn from PdfCraft's built-in Thai face (a build without one refuses it). Any other value whose characters the field's font can't draw (Chinese in a Helvetica field) is still saved; `warnings` in the result names the field and character: PdfCraft draws `?` there and asks other viewers to redraw the field from its value. `warnings` also lists the errors of the form's scripts that the change ran, including the messages that they were stopped or turned off.",
        )
        .with(schema(json!({ "doc": doc(), "values": { "type": "object", "description": "Field name → value." } }), &["doc", "values"])),
        t(
            "form_focus",
            "Move the focus into or out of a field",
            "A field gains (event enter) or loses (event exit) focus, as when someone clicks or tabs into or out of it, and the dynamic XFA form's enter or exit scripts for it run; on another form, the widget's own On Focus or On Blur JavaScript runs, if it has one (see also js_event). widget picks the radio button or copy of the field (1-based, default 1; see form_fields). What the scripts change is one undoable edit, and none when they change nothing. Changing a field's value (form_fill) runs its exit scripts already, so the next exit of that field doesn't run them again. Returns changed, and the scripts' alerts, console output, requests and errors.",
        )
        .with(schema(
            json!({
                "doc": doc(),
                "field": { "type": "string", "description": "Field name (from form_fields)." },
                "event": { "type": "string", "enum": ["enter", "exit"] },
                "widget": { "type": "integer", "minimum": 1, "description": "Widget of the field (1-based, default 1): a radio button of the group, or a copy of the field." },
            }),
            &["doc", "field", "event"],
        )),
        t("form_reset", "Clear form", "Reset fields to their default values: all of them, or only those listed. Undoable.")
            .destructive()
            .with(schema(json!({ "doc": doc(), "fields": { "type": "array", "items": { "type": "string" } } }), &["doc"])),
        t(
            "form_add_field",
            "Prepare form: add a field",
            "Add a form field on a page. type: text, date, checkbox, radio, combo, list, button, image (a picture placeholder; fill it with form_set_image), signature. rect in points from the top-left of the displayed page [x0, y0, x1, y1]. name defaults to Acrobat's next free name (Text1, Check Box1, Group1, Dropdown1, List Box1, Button1, Image1, Signature1, Date1); a dotted name such as MASTER.first makes the field first under the parent field MASTER. Radio buttons join the radio group named by group (a new group otherwise) with the export value export. Returns the field's name. Undoable.",
        )
        .with(schema(
            json!({
                "doc": doc(),
                "page": { "type": "integer", "minimum": 1 },
                "type": { "type": "string", "enum": ["text", "date", "checkbox", "radio", "combo", "list", "button", "image", "signature"] },
                "rect": { "type": "array", "items": { "type": "number" }, "minItems": 4, "maxItems": 4 },
                "name": { "type": "string" },
                "multiline": { "type": "boolean" },
                "group": { "type": "string", "description": "Radio group to join." },
                "export": { "type": "string", "description": "Radio button export value (default Choice1)." },
                "options": { "type": "array", "items": { "type": "string" }, "description": "Combo box / list box items." },
                "editable": { "type": "boolean", "description": "Combo box accepts typed text." },
                "multi_select": { "type": "boolean" },
                "caption": { "type": "string", "description": "Button label." },
            }),
            &["doc", "page", "type", "rect"],
        )),
        t(
            "form_add_field_table",
            "Prepare form: add a table of text fields",
            "Divide rect into rows and columns of fields, one per cell, as one undo step. By default these are new text fields; source_field copies an existing text field or check box with its properties and value into independent fields. rect in points from the top-left of the displayed page [x0, y0, x1, y1]; rows 1-100 from the top; columns 1-50, or as many as names or widths list. Each column names its cells from its pattern in names: an N on its own after _ - / or : (price_N), # or {row} is the row number, {col} the column number, {seq} counts every cell along the rows, starting at first_row; with none of them the row number goes at the end. Rows count from first_row (default 1). Without names the columns are Table1_N, Table1_c2_N, … using the first free TableK. widths are relative (default equal); row_gap and column_gap are points between cells (default 0). Nothing is added if a cell would be under 4 points or a name would contain a period, repeat, or already exist; the error says which. Returns the fields' names. Undoable.",
        )
        .cmd("form.add.text_table")
        .with(schema(
            json!({
                "doc": doc(),
                "page": { "type": "integer", "minimum": 1 },
                "rect": { "type": "array", "items": { "type": "number" }, "minItems": 4, "maxItems": 4 },
                "rows": { "type": "integer", "minimum": 1, "maximum": 100 },
                "columns": { "type": "integer", "minimum": 1, "maximum": 50 },
                "names": { "type": "array", "items": { "type": "string" }, "description": "One name pattern per column." },
                "widths": { "type": "array", "items": { "type": "number", "exclusiveMinimum": 0 }, "description": "Relative column widths, one per column." },
                "row_gap": { "type": "number", "minimum": 0 },
                "column_gap": { "type": "number", "minimum": 0 },
                "first_row": { "type": "integer", "minimum": 0, "maximum": 99999 },
                "source_field": { "type": "string", "description": "Copy this existing text field or check box into each cell instead of creating blank text fields." },
                "source_widget": { "type": "integer", "minimum": 1, "description": "1-based widget of source_field (default 1)." },
            }),
            &["doc", "page", "rect", "rows"],
        )),
        t("stamp_custom", "Add a custom stamp", "Stamp a picture: a PDF page (file_page, default 1, kept as vector content in a form XObject) or an image file. Either centred at at [x, y] (points from the top-left of the displayed page) at its natural size, at most 200 pt, or fitted inside rect [x0, y0, x1, y1] (the same coordinates; each side 1–14400 pt), scaled to keep its shape and centred in the box. Like at, rect is not clipped to the page. Pass at or rect, not both. name labels it (default: the file name). line adds a text line under the picture with {name} (the author), {date} and {time} filled in now, as a dynamic stamp. Undoable.")
            .cmd("comment.stamp")
            .with(schema(
                json!({
                    "doc": doc(),
                    "page": { "type": "integer", "minimum": 1 },
                    "path": { "type": "string" },
                    "at": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 },
                    "rect": { "type": "array", "items": { "type": "number" }, "minItems": 4, "maxItems": 4 },
                    "file_page": { "type": "integer", "minimum": 1 },
                    "name": { "type": "string" },
                    "author": { "type": "string" },
                    "line": { "type": "string", "maxLength": 200 },
                }),
                &["doc", "page", "path"],
            )),
        t("model_add", "Add a 3D model", "Add a 3D model (Acrobat: Rich Media ▸ Add 3D): the U3D or PRC file at path, recognised by its first bytes, as a 3D annotation in rect [x0, y0, x1, y1] (points from the top-left of the displayed page; each side 1–14400 pt; at most 256 MiB). Its poster, what prints and what readers show until the model is activated, is the picture at poster (a PDF page, poster_page default 1, or an image) fitted inside rect keeping its shape and centred; without poster, a frame labelled \"3D model\". activation: click (default), page_open or page_visible. name is its description (default: the file name). No views are added: readers open the model on its own default view. Undoable.")
            .with(schema(
                json!({
                    "doc": doc(),
                    "page": { "type": "integer", "minimum": 1 },
                    "path": { "type": "string" },
                    "rect": { "type": "array", "items": { "type": "number" }, "minItems": 4, "maxItems": 4 },
                    "poster": { "type": "string" },
                    "poster_page": { "type": "integer", "minimum": 1 },
                    "activation": { "type": "string", "enum": ["click", "page_open", "page_visible"] },
                    "name": { "type": "string" },
                }),
                &["doc", "page", "path", "rect"],
            )),
        t("form_set_image", "Set an image field's picture", "Show an image file (PNG, JPEG, TIFF, GIF or BMP) in an image field or button, scaled to fit and centred (what clicking an image field does). On an XFA form the picture is kept in its data too (base64, as Designer saves it) and the form shows it from there. Undoable.")
            .with(schema(json!({ "doc": doc(), "field": { "type": "string" }, "field_id": {"type":"integer","minimum":0,"maximum":281474976710655u64,"description":"Optional exact document-local identity from form_fields; requires matching field name."}, "path": { "type": "string" } }), &["doc", "field", "path"])),
        t(
            "form_set_props",
            "Field properties",
            "Change field properties: give field for one field, or fields for a list of unique field names (1–1000). A bulk change is atomic and one Undo step; an invalid or locked field leaves every field unchanged. Only the given properties change, and partial appearance changes preserve each field's other colours and font. name (rename: a dotted name such as MASTER.first is the full name and moves the field under those parent fields; a plain name renames it within its parent), rect (position), rotation and caption require a single field. A rename also renames the field in the calculations that read it (calculate field lists and notation, and getField calls naming it in a string literal; names built at run time are not rewritten), in the same Undo step, and formulas_updated lists the fields whose calculation changed. caption changes one push-button normal label (widget: 1-based index, default 1); an empty string clears it. Other widgets and icon-only layouts are preserved. General and Options: tooltip, read_only, required, multiline, max_length (0 = no limit), options (combo/list items), font_size (0 = auto), format, validate, calculate (Acrobat's native AF rules). Options: align (left, center, right), default (Reset form's value; check boxes/radio buttons use their on state, \"\" for off), flags { scroll, rich_text, password, file_select, spell_check, comb (needs max_length), sort, editable, multi_select, commit_immediately }, check_style (check boxes/radio buttons: check, circle, cross, diamond, square, star). rotation is 0, 90, 180 or 270 degrees counterclockwise; the field keeps its rectangle and its content turns inside it. Undoable.",
        )
        .with(schema(
            json!({
                "doc": doc(),
                "field": { "type": "string", "description": "The field's current name." },
                "fields": { "type": "array", "items": { "type": "string" }, "minItems": 1, "maxItems": 1000, "uniqueItems": true, "description": "Apply the same changes to these fields in one atomic edit. Use either field or fields." },
                "name": { "type": "string" },
                "tooltip": { "type": "string" },
                "export_value": { "type": "string", "description": "Checkbox/radio export value; preserves appearance states and selection. Requires a single field." },
                "caption": { "type": "string", "description": "Normal push-button label; an empty string clears it. Requires a single field." },
                "widget": { "type": "integer", "minimum": 1, "description": "Widget whose caption or export value changes (1-based, default 1). Requires caption or export_value. See form_fields.captions and export_values." },
                "read_only": { "type": "boolean" },
                "required": { "type": "boolean" },
                "multiline": { "type": "boolean" },
                "max_length": { "type": "integer", "minimum": 0 },
                "options": { "type": "array", "items": { "type": "string" } },
                "align": { "type": "string", "enum": ["left", "center", "right"] },
                "locked": { "type": "boolean", "description": "Lock the field's properties (only unlocking is accepted while locked)." },
                "default": { "type": "string" },
                "check_style": { "type": "string", "enum": ["check", "circle", "cross", "diamond", "square", "star"], "description": "Check boxes and radio buttons: the mark shown when on." },
                "flags": { "type": "object", "additionalProperties": { "type": "boolean" } },
                "font_size": { "type": "number", "minimum": 0 },
                "rect": { "type": "array", "items": { "type": "number" }, "minItems": 4, "maxItems": 4, "description": "Move/resize: points from the top-left of the displayed page." },
                "rotation": { "type": "integer", "enum": [0, 90, 180, 270], "description": "Widget rotation in degrees, counterclockwise. The field keeps its rectangle; its content turns inside it." },
                "appearance": { "type": "object", "description": "Appearance tab: border, fill, text_color (#RRGGBB, a name or \"none\"), width (0–12 points; 1 thin, 2 medium, 3 thick), style (solid, dashed, beveled, inset, underline), font (helvetica, times, courier)." },
                "format": { "description": "Format tab: {\"type\": \"number\", \"decimals\": 2, \"currency\": \"$\", \"separator\": 0-4, \"negative\": 0-3}, {\"type\": \"percent\"}, {\"type\": \"date\"|\"time\", \"pattern\": \"mm/dd/yyyy\"}, {\"type\": \"zip\"|\"zip4\"|\"phone\"|\"ssn\"}, {\"type\": \"mask\", \"mask\": \"AA-9999\"}, or \"none\"." },
                "validate": { "description": "Validate tab: {\"min\": 0, \"max\": 100} (either may be left out, or null) or \"none\"." },
                "calculate": { "description": "Calculate tab: {\"op\": \"sum\"|\"product\"|\"average\"|\"min\"|\"max\", \"fields\": [\"a\", \"b\"]}, {\"notation\": \"Price * Qty\"} (simplified field notation), or \"none\"." },
            }),
            &["doc"],
        )),
        t("form_tab_order", "Set the tab order", "Set the tab order of pages (default all): row (top to bottom, left to right; right to left in a document bound on the right), column, structure, or annotations (unspecified). Or order tabs manually: `field` with `move` earlier|later moves that field one place on its page. Without `order` or `field` it only reads. Returns the resulting order of fields (`tab_order`) and each page's tab order (`page_tabs`, as Page properties ▸ Tab Order shows it). Undoable.")
            .with(schema(
                json!({ "doc": doc(), "order": { "type": "string", "enum": ["row", "column", "structure", "annotations"] }, "pages": pages("to set (default: all)"), "field": { "type": "string" }, "move": { "type": "string", "enum": ["earlier", "later"] } }),
                &["doc"],
            )),
        t("form_calculation_order", "Read or set the calculation order", "The calculated fields in the order they calculate (Acrobat: Set Field Calculation Order), each with its `formula` (as form_fields shows calculate), the fields it reads (`reads`; a script's names built at run time aren't known) and its `issues`: missing_field (it reads `field`, which the form doesn't have, so it gets no value there), runs_too_early (it reads `field`, which calculates after it, so it shows a stale value), cycle (it reads `fields`, which read it back: no order fixes that, a formula has to change) and not_in_order (the PDF's order leaves it out, so other viewers may not calculate it) and built_names (its script also reads fields by names it builds at run time, which aren't checked). `extra` lists entries of the PDF's order that calculate nothing. Without a change it only reads. Changes, one at a time: `order` (these fields first, in this order, then the other calculated fields in their order), `field` with `move` earlier|later (one place), or `fix` true (only what must move moves, so every field calculates after the fields it reads, and the extra entries go). A change recalculates the form. Undoable.")
            .cmd("form.calculation_order")
            .with(schema(
                json!({ "doc": doc(), "order": { "type": "array", "items": { "type": "string" } }, "field": { "type": "string" }, "move": { "type": "string", "enum": ["earlier", "later"] }, "fix": { "type": "boolean" } }),
                &["doc"],
            )),
        t("doc_export_data", "Export comments or form data", "Write comments and/or form data to path; the extension picks the format: .xfdf or .fdf (comments and/or fields), .xml, .csv or .txt (form data). For an XFA form, .xml is its data alone (rooted at the form's root data node, as Acrobat exports it) and .xdp an XML Data Package holding the whole datasets. what: all (default), comments, fields.")
            .destructive()
            .with(schema(json!({ "doc": doc(), "path": { "type": "string" }, "what": { "type": "string", "enum": ["all", "comments", "fields"] } }), &["doc", "path"])),
        t("doc_import_data", "Import comments or form data", "Import comments and/or field values from an XFDF, FDF, XML, CSV or tab-delimited text file (detected from its content), or the comments of another PDF, each onto the page with the same number (comments on pages past this document's last page are left out). Comments with the same name are replaced; values go through the form's formats and validation. For an XFA form, an XDP, datasets or data XML file replaces the form's data: a laid-out form is laid out again from it (rows included) and its calculations run. Undoable. The result lists in `import_repairs` what this import left out (values the form refused, comments taken without their appearance); the import fails instead only when the form refuses every value and no comment is taken.")
            .with(schema(json!({ "doc": doc(), "path": { "type": "string" } }), &["doc", "path"])),
        t("form_copy_field", "Copy and paste a field", "Prepare form ▸ copy and paste: a new field of its own (its own name and value) with the field's type, flags, options, value, appearance and actions, on page, moved by dx and dy (points right and down on the displayed page, default 0). Every widget of the field is copied; a signature's value is not. Returns the new field's name (the next free one: Check Box1 → Check Box2). Undoable.")
            .with(schema(
                json!({ "doc": doc(), "field": { "type": "string" }, "page": { "type": "integer", "minimum": 1 }, "dx": { "type": "number" }, "dy": { "type": "number" } }),
                &["doc", "field", "page"],
            )),
        t("form_delete_field", "Delete a field", "Delete a form field and all its widgets, or with widget only that one: one radio button of a group (widget n is the nth of the radio group's options in form_fields), or one copy of a duplicated field. A field's last widget takes the field with it. Undoable.")
            .destructive()
            .with(schema(json!({ "doc": doc(), "field": { "type": "string" }, "widget": { "type": "integer", "minimum": 1, "description": "Delete only this widget (1-based)." } }), &["doc", "field"])),
        t(
            "redact_mark",
            "Mark for redaction",
            "Mark content for redaction (nothing is removed until redact_apply). One of: rect [x0, y0, x1, y1] (points from the top-left of the displayed page) with page; find (text, every match); words (a list of words or phrases, every match of each; the result's matched_words says how many marks each made); pattern (phone, email, credit-card, ssn, date, iban: every match, Acrobat's Search & Redact patterns); regex (your own regular expression, every match, on the page text with words and lines separated by one space; Rust regex syntax: linear-time, no look-around or back-references, case-sensitive unless (?i), at most 1024 bytes, more than 10000 matches on one page fail the call, matches of the empty string are refused) with optional validate (luhn, mod97, iban: keep a match only if its checksum holds); whole_pages: true. find and words accept case_sensitive and whole_words (both default false). Select one page with page or multiple with pages (default all); do not pass both. rect requires page. overlay: text shown on the box once applied, or code_set (foia: U.S. FOIA (b)(1)(A)…(b)(9); privacy-act: U.S. Privacy Act (d)(5), (j)(1)…(k)(7)) with codes, shown as \"(b)(6), (b)(7)(C)\"; fill: box colour (default black). Undoable.",
        )
        .with(schema(
            json!({
                "doc": doc(),
                "page": { "type": "integer", "minimum": 1, "description": "Single page to mark; mutually exclusive with pages." },
                "rect": { "type": "array", "items": { "type": "number" }, "minItems": 4, "maxItems": 4 },
                "find": { "type": "string", "minLength": 1 },
                "words": { "type": "array", "items": { "type": "string", "minLength": 1 }, "minItems": 1, "maxItems": 1000 },
                "case_sensitive": { "type": "boolean", "description": "Match letter case for find or words (default false)." },
                "whole_words": { "type": "boolean", "description": "Match whole words for find or words (default false)." },
                "pattern": pattern_enum(),
                "regex": { "type": "string", "minLength": 1, "maxLength": 1024, "description": "Regular expression (Rust regex syntax), at most 1024 bytes (maxLength counts characters, the limit is bytes); every match is marked." },
                "validate": { "type": "string", "enum": ["luhn", "mod97", "iban"], "description": "With regex: keep a match only if its checksum is valid (spaces and hyphens ignored)." },
                "whole_pages": { "type": "boolean" },
                "pages": pages("to search or mark (default: all); mutually exclusive with page, and not valid with rect"),
                "overlay": { "type": "string" },
                "code_set": { "type": "string", "enum": ["foia", "privacy-act"] },
                "codes": { "type": "array", "items": { "type": "string" }, "minItems": 1, "description": "Redaction codes from code_set, e.g. [\"(b)(6)\"]." },
                "fill": { "type": "string", "description": "#RRGGBB or a colour name." },
                "author": { "type": "string" },
            }),
            &["doc"],
        )),
        t(
            "redact_apply",
            "Apply redactions",
            "Apply the redaction marks (all, or those on pages): text, images, vectors, comments and form fields under them are removed for good and boxes are drawn in their place. A verification pass fails the operation if anything readable remains. Document metadata (Info entries, the document's and pages' XMP) that repeats the removed text is removed too, and so is the document's and pages' XMP that carries a thumbnail (xmp:Thumbnails), a picture of the page as it was; when the document XMP goes, identification says what became of its PDF/A and PDF/UA claims (pdfa, pdfua: none, kept when written back in a packet holding only the identification, or lost). still_holding counts the places applying leaves as they are that still hold the removed text: bookmarks (titles), attachments (names, file names, descriptions), comments (text, rich text, subject or author of those that remain) and xmp (XMP on images, fonts, forms, annotations and other objects), with their total; doc_remove_hidden removes them. unsearched: true means the removed text couldn't be searched for, so every such place holding any text is counted. Undoable until saved; the saved file no longer contains the content. The result's save_as is the document's name with _Redacted before the extension (contract.pdf gives contract_Redacted.pdf; a name that already ends in _Redacted is unchanged); pass it to doc_save as path to save under that name.",
        )
        .destructive()
        .with(schema(json!({ "doc": doc(), "pages": pages("whose marks to apply (default: all)") }), &["doc"])),
        t("redact_clear", "Remove redaction marks", "Remove every redaction mark without applying it. Undoable.")
            .destructive()
            .with(schema(json!({ "doc": doc() }), &["doc"])),
        t(
            "page_cut",
            "Cut pages (Knife)",
            "Cut pages into parts, each part a page of its own right after the original: axis vertical (side by side, left first) or horizontal (one above the other, top first), at the given places measured on the page as shown (units pt from the left or top edge, the default, or fraction of its width or height), the same on every page in pages. right_to_left: true puts the right (or bottom) part first, for books read that way. Each part shows its part through its media and crop boxes; nothing is erased unless trim_outside: true, which erases each part's text, images and drawings outside it (as page_erase does), so a half's text is its own. Annotations go to the part holding their centre. Returns cut: each page's parts, 1-based. Undoable.",
        )
        .with(schema(
            json!({
                "doc": doc(),
                "pages": pages("to cut"),
                "axis": { "type": "string", "enum": ["vertical", "horizontal"] },
                "at": { "type": "array", "items": { "type": "number" }, "minItems": 1, "maxItems": 15 },
                "units": { "type": "string", "enum": ["pt", "fraction"] },
                "right_to_left": { "type": "boolean" },
                "trim_outside": { "type": "boolean" },
            }),
            &["doc", "pages", "axis", "at"],
        )),
        t(
            "page_erase",
            "Erase content",
            "Erase the page's content under rects ([x0, y0, x1, y1] each, points from the top-left of the displayed page): glyphs are cut out of their lines with the rest in place, images and vectors removed or clipped. kinds: any of text, images, vectors (the default, all three) and annotations (comments, links and fields there; off by default). rule: centre (default: a glyph goes when its centre is inside, as a selection takes it) or overlap (any real overlap, as redaction). No box is drawn and nothing is marked. An ordinary edit, undoable and saved incrementally, so an earlier revision still holds the content: use redact_mark and redact_apply to remove it for good. Returns erased: how many glyphs, images and path parts went.",
        )
        .destructive()
        .with(schema(
            json!({
                "doc": doc(),
                "page": { "type": "integer", "minimum": 1 },
                "rects": { "type": "array", "items": { "type": "array", "items": { "type": "number" }, "minItems": 4, "maxItems": 4 }, "minItems": 1, "maxItems": 4096 },
                "kinds": { "type": "array", "items": { "type": "string", "enum": ["text", "images", "vectors", "annotations"] }, "minItems": 1 },
                "rule": { "type": "string", "enum": ["centre", "overlap"] },
            }),
            &["doc", "page", "rects"],
        )),
        t(
            "doc_hidden_info",
            "Find hidden information",
            "What Remove Hidden Information would remove, by category (metadata, attachments, comments, form-fields, hidden-text, hidden-layers, bookmarks, links-actions-scripts, private-data) with counts. A page that can't be read in full (its content streams don't decode, or they or a form they draw hold bytes the parser can't read or an inline image whose end is a guess) counts as one item of hidden-text and of hidden-layers: removing either category then fails on that page. With form-fields removed too, a field's appearance becomes page content and is read the same way, though it isn't counted here.",
        )
        .ro()
        .with(schema(json!({ "doc": doc() }), &["doc"])),
        t(
            "doc_remove_hidden",
            "Remove hidden information / Sanitize",
            "Remove the listed categories (see doc_hidden_info), or every category when none are listed (Sanitize Document). Fails when the listed categories hold nothing. Form fields are flattened so their values stay visible. The next save rewrites the whole file. Undoable until saved.",
        )
        .destructive()
        .with(schema(
            json!({
                "doc": doc(),
                "categories": { "type": "array", "items": { "type": "string", "enum": ["metadata", "attachments", "comments", "form-fields", "hidden-text", "hidden-layers", "bookmarks", "links-actions-scripts", "private-data"] } },
            }),
            &["doc"],
        )),
        t(
            "doc_audit_redactions",
            "Audit faux redactions",
            "Find faux redactions: opaque covers painted over text that is still extractable (filled rectangles, thick marker-style strokes, dark opaque Highlight annotations), text whited out under an opaque white rectangle, and /Redact annotations that were marked but never applied. Paint-order and colour-aware: a cover counts only when painted after the text and dark enough to hide it (page backgrounds and light shading are not flagged); a white rectangle over dark text is reported apart. Each finding reports the 1-based page, the kind (covered-text, hidden-under-white or unapplied-mark), the rectangle, and the hidden text. Fails closed: unreadable content is an error, never a clean bill. A properly applied redaction removes the text and never flags.",
        )
        .ro()
        .with(schema(json!({ "doc": doc() }), &["doc"])),
        t("printers", "List printers", "The printers the system's print spooler knows (CUPS on macOS and Linux), with the default marked.").ro().with(schema(json!({}), &[])),
        t("print_color_profiles", "List printer colour profiles", "The RGB and grey ICC profiles installed on this computer that doc_print can convert the pages into (color_management app): name, path and color_space. Windows: the system colour folder; macOS: the ColorSync folders; Linux: the shared and per-user icc folders. CMYK profiles are left out: the printed pictures are RGB.")
            .ro()
            .with(schema(json!({}), &[])),
        t("printer_options", "List printer options", "A printer driver's own job options (CUPS: from its PPD), such as the paper tray, paper type or finishing: key, label, group, default and choices. Pass chosen values to doc_print as options. Empty on Windows, where the driver's preferences window holds them.")
            .ro()
            .with(schema(json!({ "printer": { "type": "string" } }), &["printer"])),
        t(
            "printer_papers",
            "List printer paper sizes",
            "The media sizes (names and dimensions in points) and default paper supported by a printer driver (CUPS: its PPD's, by the driver's names, the default being its *DefaultPageSize; a job on one, or on a standard size of one, is fed it under the PPD's own keyword). Pass printer: a name from printers, or \"default\".",
        )
        .ro()
        .with(schema(json!({ "printer": { "type": "string" } }), &["printer"])),
        t(
            "doc_print",
            "Print",
            "Print with Acrobat's Print dialog options, or save the print-ready PDF. pages: a range such as \"1-3, 6, 9-\" (page labels allowed, \"(n)\" for the nth page whatever its label, unless a page is labelled exactly \"(n)\", since labels are looked up first; default all); subset odd/even (by page number, as Acrobat counts them: pages 2, 7-10 with even prints 2, 8 and 10, not every second page of the range); reverse. layout: fit (default), actual, shrink, custom (scale %), multiple (per_sheet 2/4/6/9/16, which turns the sheet to suit the grid, or a custom grid of cols across by rows down, each 1-99, on the sheet as oriented (auto prints portrait); order, border, auto_rotate; cut-stack order arranges single-sided sheets for cutting into piles and stacking left to right, top to bottom, keeping sheet order within each pile; duplex must be off), booklet (booklet_subset both/front/back, binding left/right; a booklet sets two-sided itself, as Acrobat does: both flips on the short edge, front or back prints one-sided), poster (scale %, overlap pt, cut_marks). marks (Acrobat's Marks and Bleeds, with a one-page-a-sheet layout: fit, actual, shrink or custom): a list of all, trim, bleed, registration, color_bars and page_info (document name, page n of N, date), drawn around each page on the printed copy only, in registration colour except the colour bars, at marks_weight points (0.1 to 4, default 0.25); the page is widened for them, so fit shrinks it to make room, and marks the document already has print once; not with as_image, color_management app or area. orientation auto/portrait/landscape; comments_forms document / document-and-markups (default) / document-and-stamps / form-fields-only; paper Letter/Legal/Tabloid, ARCH A/B/C/D/E1/E, ANSI C/D/E, A0/A1/A2/A3/A4/A5/A6, US #10 Envelope, a driver paper name from printer_papers, or dimensions \"<w>x<h>\"; when printer is given and paper is omitted, uses the printer's default paper if available; use layout actual for 100% in the print-ready PDF; printer drivers may still substitute paper or scale. Then path (save) or printer (a name or \"default\") with copies, collate, duplex off/long-edge/short-edge, grayscale, and options (driver options from printer_options, CUPS). color_management app (Acrobat's Color Handling, the app managing colours) prints the pages as images converted into color_profile with rendering_intent and black_point_compensation; turn the driver's own colour management off for that job, or the printer converts them again. Any caller-supplied `media` option is replaced by the paper the document was laid out on."
        )
        .with(schema(
            json!({
                "doc": doc(),
                "pages": { "type": "string" },
                "subset": { "type": "string", "enum": ["all", "odd", "even"] },
                "reverse": { "type": "boolean" },
                "layout": { "type": "string", "enum": ["fit", "actual", "shrink", "custom", "multiple", "booklet", "poster"] },
                "scale": { "type": "number", "exclusiveMinimum": 0 },
                "per_sheet": { "type": "integer", "minimum": 1, "maximum": 256 },
                "cols": { "type": "integer", "minimum": 1, "maximum": 99, "description": "Custom pages per sheet: columns across the sheet; give rows too, and no per_sheet." },
                "rows": { "type": "integer", "minimum": 1, "maximum": 99, "description": "Custom pages per sheet: rows down the sheet; give cols too, and no per_sheet." },
                "order": { "type": "string", "enum": ["horizontal", "horizontal-reversed", "vertical", "vertical-reversed", "cut-stack"] },
                "border": { "type": "boolean" },
                "auto_rotate": { "type": "boolean" },
                "booklet_subset": { "type": "string", "enum": ["both", "front", "back"] },
                "binding": { "type": "string", "enum": ["left", "right"] },
                "creep": { "type": "number", "minimum": 0, "maximum": 10, "description": "Booklet creep compensation: points each sheet's pages move toward the fold, times the sheet's place from the outside (default 0)." },
                "overlap": { "type": "number", "minimum": 0 },
                "cut_marks": { "type": "boolean" },
                "marks": { "type": "array", "items": { "type": "string", "enum": ["all", "trim", "bleed", "registration", "color_bars", "page_info"] }, "description": "Printer's marks drawn around each page on the printed copy only (one page a sheet; not with as_image, color_management app or area)." },
                "marks_weight": { "type": "number", "minimum": 0.1, "maximum": 4, "description": "With marks: their line weight in points (default 0.25)." },
                "orientation": { "type": "string", "enum": ["auto", "portrait", "landscape"] },
                "comments_forms": { "type": "string", "enum": ["document", "document-and-markups", "document-and-stamps", "form-fields-only"] },
                "paper": { "type": "string", "description": "A paper name (US Letter, A4…) or a size of its own such as 8.5x14in, 210x297mm, 10x15cm or 612x792pt (1 to 200 inches a side). The paper the document is laid out on determines the `media` option sent to the printer; any caller-supplied `media` option in `options` is replaced by this paper." },
                "path": { "type": "string" },
                "printer": { "type": "string" },
                "copies": { "type": "integer", "minimum": 1, "maximum": 999 },
                "collate": { "type": "boolean" },
                "duplex": { "type": "string", "enum": ["off", "long-edge", "short-edge", "printer"], "description": "Two-sided printing (default off); printer uses the printer's current default: Windows sends its duplex setting when supported, otherwise preserves the driver default, including manual two-sided preferences; CUPS leaves the setting unspecified." },
                "grayscale": { "type": "boolean" },
                "area": { "type": "array", "items": { "type": "number" }, "minItems": 4, "maxItems": 4, "description": "Print a selected area: [x0, y0, x1, y1] in points from the top-left of the displayed page, of the one page in pages, sized by layout fit/actual/shrink/custom." },
                "as_image": { "type": "boolean", "description": "Print as image (Acrobat's Advanced Print Setup): every page rendered to a picture at dpi before it is placed on the paper, for printers that skip text, shading or transparency; the print is no longer searchable text, and with grayscale the pictures are grey, so the printer isn't asked for grayscale (a driver without that setting still prints them)." },
                "dpi": { "type": "number", "minimum": 72, "maximum": 600, "description": "Resolution for as_image (default 300)." },
                "black_only": { "type": "boolean", "description": "Print colours as black: the pages print as images (dpi applies) in pure black and white, every pixel that isn't white turned solid black, so a monochrome printer has no grey or colour to screen. Can't be combined with color_management app." },
                "options": { "type": "object", "additionalProperties": { "type": "string" }, "description": "Printer driver options from printer_options: key → choice value. Any caller-supplied `media` option is replaced by the paper the document was laid out on." },
                "color_management": { "type": "string", "enum": ["printer", "app"], "description": "Who converts the colours: printer (default, the driver does) or app, which prints the pages as images (dpi, grayscale apply) converted from sRGB into color_profile." },
                "color_profile": { "type": "string", "description": "For color_management app: a name or file name from print_color_profiles, or the path of an RGB or grey ICC printer profile." },
                "rendering_intent": { "type": "string", "enum": ["perceptual", "relative", "saturation", "absolute"], "description": "For color_management app: how colours the printer can't reach are mapped (default relative colorimetric)." },
                "black_point_compensation": { "type": "boolean", "description": "For color_management app: map sRGB black onto the printer's darkest black, so shadows stay apart instead of clipping (default true; no effect with absolute)." },
            }),
            &["doc"],
        )),
        t("content_list", "List added content", "Text and images added with page_add_text/page_add_image (or Edit a PDF ▸ Add content), per page with a 1-based index, rect (points from the top-left of the page), and text style; text painted in gray or CMYK also has gray (its level) or cmyk ([c, m, y, k]).")
            .ro()
            .with(schema(json!({ "doc": doc() }), &["doc"])),
        t(
            "page_add_text",
            "Add text to a page",
            "Add text as page content (not a comment). Place it with at [x, y] (top-left, points from the top-left of the displayed page) and width (wrap width, default 200), or rect. Newlines start new lines; long lines wrap. Style: font helvetica/times/courier, size, bold, italic, color (#RRGGBB or a name, painted in RGB) or, for print, gray (0 black to 1 white, painted in DeviceGray) or cmyk ([c, m, y, k], each 0 to 1, painted in DeviceCMYK; [0, 0, 0, 1] is 100 K black), one of the three, align left/center/right, char_spacing (points after each character). Text must be Western European (WinAnsi) characters, or Arabic, Hebrew or Thai when the build has their craft-fonts faces (drawn right to left where the text is); others are refused. It stays editable with content_update. Undoable.",
        )
        .cmd("edit.text")
        .with(schema(
            json!({
                "doc": doc(), "page": { "type": "integer", "minimum": 1 }, "text": { "type": "string", "minLength": 1 },
                "at": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 },
                "width": { "type": "number", "exclusiveMinimum": 0 },
                "rect": { "type": "array", "items": { "type": "number" }, "minItems": 4, "maxItems": 4 },
                "font": { "type": "string", "enum": ["helvetica", "times", "courier"] }, "size": { "type": "number", "minimum": 1, "maximum": 500 },
                "bold": { "type": "boolean" }, "italic": { "type": "boolean" }, "color": { "type": "string" },
                "gray": { "type": "number", "minimum": 0, "maximum": 1, "description": "DeviceGray level, 0 black to 1 white (instead of color)." },
                "cmyk": { "type": "array", "items": { "type": "number", "minimum": 0, "maximum": 1 }, "minItems": 4, "maxItems": 4, "description": "DeviceCMYK [c, m, y, k], each 0 to 1 (instead of color); [0, 0, 0, 1] is 100 K black." },
                "align": { "type": "string", "enum": ["left", "center", "right", "justify"] },
                "aligns": { "type": "array", "maxItems": 4096, "items": { "type": "string", "enum": ["left", "center", "right", "justify", "inherit"] }, "description": "Each paragraph's (line's) own alignment, by index; inherit (or legacy null) follows align." },
                "char_spacing": { "type": "number", "minimum": -500, "maximum": 500, "description": "Points after each character." },
            }),
            &["doc", "page", "text"],
        )),
        t(
            "page_add_image",
            "Add an image to a page",
            "Add an image file (PNG, JPEG, TIFF, GIF, BMP) as page content: in rect (points from the top-left of the page), or centred at its natural size (shrunk to fit). Undoable; movable with content_update.",
        )
        .cmd("edit.image")
        .with(schema(
            json!({ "doc": doc(), "page": { "type": "integer", "minimum": 1 }, "path": { "type": "string" }, "rect": { "type": "array", "items": { "type": "number" }, "minItems": 4, "maxItems": 4 } }),
            &["doc", "page", "path"],
        )),
        t("content_update", "Edit added content", "Move/resize (rect), retype (text) or restyle (font, size, bold, italic, color or gray or cmyk as page_add_text takes them, align, char_spacing in points) an added item (page, index from content_list). Images: rotate (degrees, multiple of 90, counter-clockwise), flip_h / flip_v (toggle), crop [left, bottom, right, top] as fractions trimmed, image (a file that replaces the picture). Undoable.")
            .with(schema(
                json!({
                    "doc": doc(), "page": { "type": "integer", "minimum": 1 }, "index": { "type": "integer", "minimum": 1 },
                    "rect": { "type": "array", "items": { "type": "number" }, "minItems": 4, "maxItems": 4 }, "text": { "type": "string" },
                    "font": { "type": "string", "enum": ["helvetica", "times", "courier"] }, "size": { "type": "number", "minimum": 1, "maximum": 500 },
                    "bold": { "type": "boolean" }, "italic": { "type": "boolean" }, "color": { "type": "string" },
                    "gray": { "type": "number", "minimum": 0, "maximum": 1, "description": "DeviceGray level, 0 black to 1 white (instead of color)." },
                    "cmyk": { "type": "array", "items": { "type": "number", "minimum": 0, "maximum": 1 }, "minItems": 4, "maxItems": 4, "description": "DeviceCMYK [c, m, y, k], each 0 to 1 (instead of color); [0, 0, 0, 1] is 100 K black." },
                    "align": { "type": "string", "enum": ["left", "center", "right", "justify"] },
                    "aligns": { "type": "array", "maxItems": 4096, "items": { "type": "string", "enum": ["left", "center", "right", "justify", "inherit"] }, "description": "Each paragraph's (line's) own alignment, by index; inherit (or legacy null) follows align." },
                    "char_spacing": { "type": "number", "minimum": -500, "maximum": 500, "description": "Points after each character." },
                    "rotate": { "type": "integer" }, "flip_h": { "type": "boolean" }, "flip_v": { "type": "boolean" },
                    "crop": { "type": "array", "items": { "type": "number", "minimum": 0, "maximum": 0.95 }, "minItems": 4, "maxItems": 4, "description": "Fractions trimmed: left, bottom, right, top. Left and right together, and bottom and top together, trim at most 0.95." },
                    "image": { "type": "string", "description": "Replace the picture with this file." },
                }),
                &["doc", "page", "index"],
            )),
        t(
            "content_copy",
            "Copy and paste added content",
            "Copy an added item (page, index from content_list) and paste it, as Edit ▸ Copy and Paste do: onto to_page of to_doc (by default its own page and document) as it is: a text box's text, font, size, colour, alignment and box; an image's picture, box, turns, flips and crop (within its document the same image object is drawn again; into another one the picture goes as its JPEG or JPEG 2000 file, or else a PNG, without a colour profile and with CMYK colours turned to RGB). It goes at at [x, y] (its top-left, points from the top-left of the page), else where it was, 18 points down and to the right past each copy of it already there; kept on the page. Refused when the source document doesn't allow copying. Returns the new item's page, index and rect. Undoable in the target document.",
        )
        .with(schema(
            json!({
                "doc": doc(), "page": { "type": "integer", "minimum": 1 }, "index": { "type": "integer", "minimum": 1 },
                "to_doc": { "type": "integer", "minimum": 1, "description": "The document to paste into (default doc)." },
                "to_page": { "type": "integer", "minimum": 1, "description": "The page to paste onto (default page)." },
                "at": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 },
            }),
            &["doc", "page", "index"],
        )),
        t("content_delete", "Delete added content", "Delete an added item (page, index from content_list). Undoable.")
            .destructive()
            .with(schema(json!({ "doc": doc(), "page": { "type": "integer", "minimum": 1 }, "index": { "type": "integer", "minimum": 1 } }), &["doc", "page", "index"])),
        t("link_list", "List links", "Every link: page, 1-based index (for link_edit/link_delete), rect (points from the top-left of the page), and where it goes (url, or to_page with its zoom). A relative url also has resolved_url, the address resolved against the document's base URI (catalog /URI /Base); a link active only in its /QuadPoints has active_areas, one rect per quadrilateral. With text_links: true, also the web and email addresses written as plain page text with no link over them, which the viewer opens on a click: page, rects (one per line), url, and blocked (why it won't open) when the link check refuses it. Only http, https and mailto addresses are found. At most 100 pages are read per call, from text_links_from (default 1); text_links_next_page then gives the page to continue from.")
            .ro()
            .with(schema(json!({ "doc": doc(), "text_links": { "type": "boolean" }, "text_links_from": { "type": "integer", "minimum": 1 } }), &["doc"])),
        t("link_open", "Open a linked PDF", "Follow a local GoToR link in PdfCraft: open the referenced PDF as a new document, respecting --root. page and index use link_list numbering. A named destination is looked up in the target, as the app does; one the target doesn't define is reported with a warning. Absolute file specifications require allow_absolute: true after reviewing the target; relative links need no opt-in. A GoToE link opens the PDF embedded in this document that it names (a child target), from the document itself.")
            .with(schema(
                json!({ "doc": doc(), "page": { "type": "integer", "minimum": 1 }, "index": { "type": "integer", "minimum": 1 }, "password": { "type": "string", "description": "Optional password for the linked PDF." }, "allow_absolute": { "type": "boolean", "description": "Explicitly allow an absolute local GoToR target (default false). Existing validation and --root confinement still apply." } }),
                &["doc", "page", "index"],
            )),
        t("link_add", "Add a link", "Add a link over rect on page that opens url or goes to to_page, shown at zoom: fit_page (default), fit_width, fit_height, fit_visible, actual, inherit (keep the reader's zoom) or a percentage. Appearance: visible (rectangle), color, width 1-3, highlight none/invert/outline/inset. Undoable.")
            .cmd("edit.link")
            .with(schema(
                json!({
                    "doc": doc(), "page": { "type": "integer", "minimum": 1 }, "rect": { "type": "array", "items": { "type": "number" }, "minItems": 4, "maxItems": 4 },
                    "url": { "type": "string" }, "to_page": { "type": "integer", "minimum": 1 },
                    "zoom": { "description": "fit_page, fit_width, fit_height, fit_visible, actual, inherit, or a percentage" },
                    "visible": { "type": "boolean" }, "color": { "type": "string" }, "width": { "type": "number" }, "highlight": { "type": "string", "enum": ["none", "invert", "outline", "inset"] },
                }),
                &["doc", "page", "rect"],
            )),
        t("link_edit", "Edit a link", "Change a link's rect, destination (url, or to_page and zoom as in link_add; a new to_page keeps the link's zoom, a zoom alone keeps its page) or appearance. Undoable.")
            .with(schema(
                json!({
                    "doc": doc(), "page": { "type": "integer", "minimum": 1 }, "index": { "type": "integer", "minimum": 1 },
                    "rect": { "type": "array", "items": { "type": "number" }, "minItems": 4, "maxItems": 4 },
                    "url": { "type": "string" }, "to_page": { "type": "integer", "minimum": 1 },
                    "zoom": { "description": "fit_page, fit_width, fit_height, fit_visible, actual, inherit, or a percentage" },
                    "visible": { "type": "boolean" }, "color": { "type": "string" }, "width": { "type": "number" }, "highlight": { "type": "string", "enum": ["none", "invert", "outline", "inset"] },
                }),
                &["doc", "page", "index"],
            )),
        t("link_run_javascript", "Run a link's JavaScript", "Run the JavaScript action of link `index` on page `page` (1-based, from link_list: index is the link's place among the page's annotations), as clicking it does: event.type Link, event.name Mouse Up, event.target the document, this.pageNum the link's page, in the document's script realm. answers reply to its popup menus, response dialogs and alerts in order (null cancels a menu or response; missing answers do too); a menu with no items answers null without using one. Field changes and resetForm are one undoable step; a script that fails commits nothing and its requests are dropped. Returns alerts, console, requests (page, url, open_doc and others, never carried out), error and result.")
            .destructive()
            .with(schema(json!({ "doc": doc(), "page": { "type": "integer", "minimum": 1 }, "index": { "type": "integer", "minimum": 1 }, "answers": {"type":"array","maxItems":32,"items":{"type":["string","null"],"maxLength":4096}} }), &["doc", "page", "index"])),
        t("link_delete", "Delete a link", "Delete one link (page, index from link_list). Undoable.")
            .destructive()
            .with(schema(json!({ "doc": doc(), "page": { "type": "integer", "minimum": 1 }, "index": { "type": "integer", "minimum": 1 } }), &["doc", "page", "index"])),
        t("links_from_urls", "Create links from URLs", "Find web addresses (http://, https://, www.) in the text of every page and make them clickable links, leaving out text on a layer the viewer hides (layer_set). Returns the URLs. Undoable.")
            .cmd("edit.links_from_urls")
            .with(schema(json!({ "doc": doc() }), &["doc"])),
        t("links_remove", "Remove all links", "Remove every link in the document (or on the given pages). Undoable.")
            .destructive()
            .cmd("edit.remove_links")
            .with(schema(json!({ "doc": doc(), "pages": pages("whose links to remove (default: all)") }), &["doc"])),
        t("measure_distance", "Measure distance", "Add an undoable two-point distance annotation using the scale of the first point's viewport.")
            .cmd("measure.distance").with(measure_schema()),
        t("measure_perimeter", "Measure perimeter", "Add an undoable connected-line length annotation. To include a closing edge, repeat the first point at the end.")
            .cmd("measure.perimeter").with(measure_schema()),
        t("measure_area", "Measure area", "Add an undoable area annotation from a simple polygon. The last edge closes automatically.")
            .cmd("measure.area").with(measure_schema()),
        t("measure_angle", "Measure angle", "Add an undoable angle annotation: points are an arm end, the apex and the other arm end, plus an optional fourth point whose distance from the apex sets the arc radius (the arc stays in the smaller wedge, so it passes through that point only when the point lies inside it; default: half the shorter arm, at least 20 user units). The value is in degrees and ignores the scale; an angle under 0.05°, which would be labelled 0.0°, is refused. The saved polyline draws both arms and the arc.")
            .with(measure_schema()),
        t("measure_radius", "Measure radius", "Add an undoable radius annotation for the circle that best fits three or more points picked on it (Taubin fit, refined). The line runs from the centre to the rim; the scale's X and Y must agree.")
            .with(measure_schema()),
        t("measure_diameter", "Measure diameter", "Add an undoable diameter annotation for the circle that best fits three or more points picked on it (Taubin fit, refined). The line runs rim to rim through the centre; the scale's X and Y must agree.")
            .with(measure_schema()),
        t("measure_info", "Read a measurement", "Calculate a live distance, perimeter, area, angle between two arms, radius or diameter, deltas, angle and scale without adding an annotation. Incomplete paths are allowed; a radius or diameter needs three points on the circle and also reports the fitted circle (centre, radius and residual) in the same page coordinates as the points.")
            .ro().cmd("measure.info").with(schema(json!({"doc":doc(),"page":{"type":"integer","minimum":1},"points":measure_points(),"type":{"type":"string","enum":["distance","perimeter","area","angle","radius","diameter"]}}), &["doc","page","points"])),
        t("measure_list", "List measurements", "Saved measurement annotations with calculated values, scale and vertices in display coordinates. Measurements with unsupported imported formats (compound or fractional units, non-rectilinear scales) or invalid geometry are listed under unsupported with a reason.")
            .ro().with(schema(json!({"doc":doc(),"page":{"type":"integer","minimum":1}}), &["doc"])),
        t("measure_scale", "Set or read a measurement scale", "Read the scale at a point, or add a rectangular viewport using a ratio (page_distance in page_unit on the page = distance in unit, e.g. 1 mm = 50 mm for a 1:50 plan; page_unit defaults to unit), units_per_point or two calibration points and their real-world distance. Existing measurements retain their original scales. Undoable.")
            .cmd("measure.scale").with(schema(json!({"doc":doc(),"page":{"type":"integer","minimum":1},"at":point(),"rect":{"type":"array","items":{"type":"number"},"minItems":4,"maxItems":4},"name":{"type":"string"},"unit":{"type":"string"},"precision":{"type":"integer","minimum":0,"maximum":6},"units_per_point":{"type":"number","exclusiveMinimum":0},"page_distance":{"type":"number","exclusiveMinimum":0},"page_unit":{"type":"string","enum":["pt","in","mm","cm"]},"points":measure_points(),"distance":{"type":["number","string"],"description":"Real-world length: a number in unit, or text as a drawing writes it (55 5/8\", 4'-7 1/2\", 12', 1200mm, 1.2 m); a unit the text names becomes the scale's unit."}}), &["doc","page"])),
        t("measure_snap", "Snap a measurement vertex", "Snap a point to vector paths, endpoints, midpoints or intersections. Coordinates and tolerance are in display points. Bounded extraction reports truncated geometry.")
            .ro().cmd("measure.snap").with(schema(json!({"doc":doc(),"page":{"type":"integer","minimum":1},"at":point(),"tolerance":{"type":"number","minimum":0,"maximum":10000},"endpoints":{"type":"boolean"},"midpoints":{"type":"boolean"},"intersections":{"type":"boolean"},"paths":{"type":"boolean"}}), &["doc","page","at"])),
        t("measure_export", "Export measurements as CSV", "Atomically write saved measurement values, labels, authors and scale ratios as spreadsheet-safe CSV. Returns how many unsupported measurements were left out.")
            .cmd("measure.export").with(schema(json!({"doc":doc(),"out":path_arg()}), &["doc","out"])),
        t("measure_groups", "List measurement groups", "Every measurement group (id, name) with the measurements in it (page and index as measure_list numbers them). Group 0 is the default: a measurement nobody moved is in it. read_only is true when the groups were saved by a newer version, hold more groups or entries than this version reads, or are damaged (a stored list or entry this version can't read, or one listed twice), and can't be changed.")
            .ro()
            .with(schema(json!({"doc":doc()}), &["doc"])),
        t("measure_group_add", "Add a measurement group", "Add an empty, named measurement group; returns its id as group. Names are unique, ignoring case. Undoable.")
            .with(schema(json!({"doc":doc(),"name":{"type":"string","minLength":1,"maxLength":256,"description":"At most 256 UTF-8 bytes after trimming."}}), &["doc","name"])),
        t("measure_group_rename", "Rename a measurement group", "Rename a measurement group, the default one (0) included. Undoable.")
            .with(schema(json!({"doc":doc(),"group":{"type":"integer","minimum":0},"name":{"type":"string","minLength":1,"maxLength":256,"description":"At most 256 UTF-8 bytes after trimming."}}), &["doc","group","name"])),
        t("measure_group_delete", "Delete a measurement group", "Delete a measurement group other than the default (0). A group with measurements in it is refused unless move_to names the group they go to. Undoable.")
            .destructive()
            .with(schema(json!({"doc":doc(),"group":{"type":"integer","minimum":0},"move_to":{"type":"integer","minimum":0}}), &["doc","group"])),
        t("measure_group_assign", "Move measurements to a group", "Move measurements (page and index from measure_list) into a measurement group; 0 puts them back in the default group. A member key other than page and index is refused, and so is anything that is not a measurement, or a measurement written inside its page's annotation list (it stays in the default group), or one the saved groups don't list yet whose shape can't be read (one already listed moves with its saved shape). One move adds at most 2^20 coordinates of new shapes to the saved groups; past that it is refused, so move fewer at once. Undoable.")
            .with(schema(json!({"doc":doc(),"group":{"type":"integer","minimum":0},"members":{"type":"array","minItems":1,"items":{"type":"object","properties":{"page":{"type":"integer","minimum":1},"index":{"type":"integer","minimum":1}},"required":["page","index"],"additionalProperties":false}}}), &["doc","group","members"])),
        t("comment_list", "List comments", "Every comment (annotation other than links, form widgets and pop-ups) with its page, index, id, type, author, text, date, rectangle, colour, review status, checkmark and replies (each with its own status and checkmark); the points that shape a line, polygon or callout, and a callout's text box. Annotations grouped with a comment (/RT /Group) are listed once, as that comment with its attributes, and named in its `group`. comment_delete deletes just the member named, as Acrobat does (Replace Text's strikeout and caret go together).")
            .ro()
            .with(schema(json!({ "doc": doc(), "page": { "type": "integer", "minimum": 1, "description": "Only this page." } }), &["doc"])),
        t(
            "comment_add",
            "Add a comment",
            "Add a comment as Acrobat's commenting tools do. Geometry is in points with the origin at the top-left of the displayed page, y down (as in page_render images at 72 dpi and text_find rects). \
             note: `at` [x, y] (icon top-left). stamp: `at` [x, y] (its centre) and `stamp`: approved, completed, confidential, draft, final, for comment, for public release, information only, not approved, not for public release, preliminary results, void, accepted, initial here, rejected, sign here, witness; dynamic: true for the dynamic approved/confidential/received/reviewed/revised stamps with a By … at … line. highlight/underline/strikeout/squiggly: `find` (text on the page to mark; every match with all: true) or `quads`. \
             rectangle/oval/textbox: `rect` [x0, y0, x1, y1]. line/arrow: `from`, `to`. Optional `endings` (two names: start, end) for a line, arrow or polyline, or one name for a callout: None, Square, Circle, Diamond, OpenArrow, ClosedArrow, Butt, ROpenArrow, RClosedArrow, Slash. An arrow without endings is None then OpenArrow. ink: `strokes` [[[x, y], …], …]. \
             polygon/cloud/polyline (connected lines): `points` [[x, y], …]. callout: `rect` (its text box), `to` (the point the arrow touches), optional `knee`. caret (inserted text): `at`, the insertion point on the baseline. replace (Replace Text): `find` or `quads` like highlight, `contents` the replacement. attachment: `path` (the file), `at`, optional `icon` (PushPin, Paperclip, Graph, Tag). Undoable. Thai in a text box or callout is drawn from PdfCraft's built-in Thai face (a build without one refuses it). Other text a text box, callout or stamp draws in the standard fonts that they can't draw (Chinese, Greek) is saved as typed and drawn as `?`; `warnings` in the result says so.",
        )
        .with(schema(
            json!({
                "doc": doc(),
                "page": { "type": "integer", "minimum": 1 },
                "type": { "type": "string", "enum": ["note", "highlight", "underline", "strikeout", "squiggly", "replace", "rectangle", "oval", "line", "arrow", "ink", "freehand_highlight", "textbox", "stamp", "polygon", "cloud", "polyline", "callout", "caret", "attachment"] },
                "path": { "type": "string", "description": "attachment: the file to attach." },
                "points": { "type": "array", "items": point(), "minItems": 2 },
                "knee": point(),
                "contents": { "type": "string", "description": "The comment text (what a text box shows)." },
                "author": { "type": "string" },
                "at": point(),
                "rect": { "type": "array", "items": { "type": "number" }, "minItems": 4, "maxItems": 4 },
                "from": point(),
                "to": point(),
                "find": { "type": "string", "description": "Text on the page to mark up (case-insensitive)." },
                "all": { "type": "boolean", "description": "Mark every match of `find` on the page, not just the first." },
                "quads": { "type": "array", "items": { "type": "array", "items": { "type": "number" }, "minItems": 8, "maxItems": 8 } },
                "stamp": { "type": "string" },
                "dynamic": { "type": "boolean" },
                "strokes": { "type": "array", "items": { "type": "array", "items": point() } },
                "icon": { "type": "string", "description": "note: Comment, Note, Help, Insert, Key, NewParagraph, Paragraph (the standard names), Check, Circle, Cross, CrossHairs, Star, RightArrow, UpArrow; attachment: PushPin, Paperclip, Graph, Tag." },
                "color": color(),
                "fill": color(),
                "opacity": { "type": "number", "minimum": 0, "maximum": 1, "description": "The whole comment's opacity (its line or border's, where its fill or text has its own)." },
                "fill_opacity": { "type": "number", "minimum": 0, "maximum": 1, "description": "The fill's own opacity: rectangle, oval, polygon, cloud, text box, typewriter text or callout." },
                "text_opacity": { "type": "number", "minimum": 0, "maximum": 1, "description": "The text's own opacity: text box, typewriter text or callout." },
                "width": { "type": "number", "minimum": 0, "description": "Line width in points." },
                "border_shape": { "type": "string", "enum": ["rectangle", "oval", "circle"], "description": "A text box's or typewriter text's border shape: an oval or a circle goes around the text box." },
                "endings": { "type": "array", "items": { "type": "string", "enum": ["None", "Square", "Circle", "Diamond", "OpenArrow", "ClosedArrow", "Butt", "ROpenArrow", "RClosedArrow", "Slash"] }, "minItems": 1, "maxItems": 2, "description": "Line endings. Two names (start, end) for a line, arrow or polyline; one name for a callout." },
                "ortho": { "type": "boolean", "description": "line/arrow/polygon/cloud/polyline: hold each end or corner level or plumb with the one before, whichever is nearer (Shift while drawing)." },
                "font_size": { "type": "number", "exclusiveMinimum": 0 },
            }),
            &["doc", "page", "type"],
        )),
        t("comment_reply", "Reply to a comment", "Add a reply to a comment's thread. Undoable.").with(schema(
            comment_ref(json!({ "text": { "type": "string", "minLength": 1 }, "author": { "type": "string" } })),
            &["doc", "text"],
        )),
        t("comment_set_status", "Set a comment's status", "Set a comment's review status (Acrobat: Set status), recorded as a status reply. Undoable.").with(schema(
            comment_ref(json!({ "status": { "type": "string", "enum": ["none", "accepted", "rejected", "cancelled", "completed"] }, "author": { "type": "string" } })),
            &["doc", "status"],
        )),
        t("sign_list", "List and validate signatures", "Every signature field with its validation: status (valid, unknown = intact but the signer isn't trusted, invalid, unsigned), read_only (the form marks the field ReadOnly, so sign_document refuses it), signer and certificate, date, reason, location, certification level, page and rect, whether PdfCraft draws that state into the signature's own appearance as displayed (verdict_shown; never written to the file), the revision it covers and changes made after signing (none, allowed, disallowed), with Acrobat-style explanations.")
            .ro()
            .with(schema(json!({ "doc": doc() }), &["doc"])),
        t("sign_id_create", "Create a digital ID", "Create a self-signed digital ID and save it as a password-protected .p12 file (Acrobat: Configure a new digital ID ▸ Create a new digital ID ▸ Save to file). Default key: 2048-bit RSA, valid 5 years.").with(schema(
            json!({
                "name": { "type": "string", "minLength": 1 },
                "organization": { "type": "string" },
                "unit": { "type": "string" },
                "email": { "type": "string" },
                "country": { "type": "string", "description": "Two-letter country code." },
                "key": { "type": "string", "enum": ["rsa2048", "rsa3072", "rsa4096", "p256"] },
                "years": { "type": "integer", "minimum": 1, "maximum": 50 },
                "password": { "type": "string", "minLength": pdfcraft_engine::sign::pkcs12::MIN_PASSWORD_CHARS },
                "path": { "type": "string", "description": "The .p12 file to write." },
            }),
            &["name", "password", "path"],
        )),
        t("sign_windows_ids", "List Windows store digital IDs", "Windows: signing identities in the Current User Personal certificate store (certificate details and the windows: reference sign_document takes). Private keys remain in CNG; Windows may ask permission to use them. `unusable` lists the store's other certificates with why they can't sign (no private key, an unsupported key type, a key CNG can't open).")
            .ro()
            .cmd("sign.digital")
            .with(schema(json!({}), &[])),
        t("sign_keychain_ids", "List Keychain digital IDs", "macOS: the signing identities in the user's keychains (certificate details and the keychain: reference sign_document takes). The private keys stay in the Keychain, which may ask the user to allow their use.")
            .ro()
            .cmd("sign.digital")
            .with(schema(json!({}), &[])),
        t("sign_document", "Sign a document", "Sign with a digital ID (a .p12/.pfx path, or on macOS a Keychain identity: \"keychain:<common name or fingerprint>\" from sign_keychain_ids, or on Windows a store identity: \"windows:<common name or fingerprint>\" from sign_windows_ids) and save the signed file to `out` (signing always saves, as in Acrobat; the document then shows the signed file). Sign an existing empty signature field (`field`), or a new one on `page` at `rect` (omit rect for an invisible signature). certify: no_changes, form_fill or comments makes a certification signature. graphic shows a picture where the signer's name would be large (Acrobat: Configure Signature Appearance): {\"image\": path} (PNG or JPEG), {\"text\": name} (typed in the Fill & Sign script font) or {\"strokes\": [[[x, y], …], …]} (y up, the drawing pad 1 wide); it needs a visible signature. appearance chooses what a visible signature shows (default: name, date and labels; reason, location and distinguished_name are off unless turned on). labels gives the words of its labels, e.g. in another language (default English: \"Digitally signed by\", \"DN: \", \"Reason: \", \"Location: \", \"Date: \"; include the separator); each must be in Western European characters (Windows-1252), the only ones the signature's font draws, or the call is refused naming the label and character. PAdES B-B, SHA-256 (SHA-384 for P-384 keys). On a dynamic (XFA) form, run_form_scripts: true runs the field's own signing scripts: preSign just before signing, so what it changes is signed too (form_scripts.changed lists each field it changed, with the values before and after), and postSign after, left unsaved. Without it they don't run, and form_scripts.skipped says the field has them.")
            .cmd("sign.digital")
            .with(schema(
                json!({
                    "doc": doc(),
                    "id": { "type": "string", "description": "Digital ID file (.p12 / .pfx), keychain: reference on macOS, or windows: reference on Windows." },
                    "password": { "type": "string" },
                    "field": { "type": "string" },
                    "page": { "type": "integer", "minimum": 1 },
                    "rect": { "type": "array", "items": { "type": "number" }, "minItems": 4, "maxItems": 4 },
                    "reason": { "type": "string" },
                    "location": { "type": "string" },
                    "contact": { "type": "string" },
                    "certify": { "type": "string", "enum": ["no_changes", "form_fill", "comments"] },
                    "graphic": {
                        "type": "object",
                        "description": "Exactly one of image, text or strokes.",
                        "properties": {
                            "image": { "type": "string", "description": "A PNG or JPEG file." },
                            "text": { "type": "string", "description": "Typed in the script font." },
                            "strokes": { "type": "array", "items": { "type": "array", "items": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 } } },
                        },
                        "minProperties": 1,
                        "maxProperties": 1,
                    },
                    "appearance": {
                        "type": "object",
                        "description": "What a visible signature shows; items not given keep their default.",
                        "properties": {
                            "name": { "type": "boolean", "description": "Default true." },
                            "date": { "type": "boolean", "description": "Default true." },
                            "reason": { "type": "boolean", "description": "Default false." },
                            "location": { "type": "boolean", "description": "Default false." },
                            "distinguished_name": { "type": "boolean", "description": "Default false." },
                            "labels": { "type": "boolean", "description": "Default true." },
                        },
                        "additionalProperties": false,
                    },
                    "labels": {
                        "type": "object",
                        "description": "The words of a visible signature's labels (at most 200 characters each, Western European characters only); labels not given stay English.",
                        "properties": {
                            "signed_by": { "type": "string", "description": "Above the name. Default \"Digitally signed by\"." },
                            "distinguished_name": { "type": "string", "description": "Before the certificate's subject. Default \"DN: \"." },
                            "reason": { "type": "string", "description": "Default \"Reason: \"." },
                            "location": { "type": "string", "description": "Default \"Location: \"." },
                            "date": { "type": "string", "description": "Default \"Date: \"." },
                        },
                        "additionalProperties": false,
                    },
                    "out": { "type": "string", "description": "Where to save the signed document." },
                    "run_form_scripts": { "type": "boolean", "description": "Run a dynamic form's preSign and postSign scripts for the field (default false)." },
                }),
                &["doc", "id", "out"],
            )),
        t("sign_trust", "Trust certificates", "Add certificates (.cer/.crt/.pem/.der, a .p7b/.p7c bundle, or the certificates in a .p12 with `password`) to the trusted certificates used to validate signatures, or clear the list (clear: true). `eu_trusted_list` loads a trust list kept apart from them, off until asked for: the path of a file of CA certificates (DER one after the other, or PEM; the EU Trusted Lists' qualified CAs, say), whose CAs may vouch for signers but never for a time-stamp authority; false removes it. The changes of one call are applied together, or not at all if an argument is bad, and every open document is revalidated once. Returns the trusted list and the loaded trust lists.").with(schema(
            json!({ "paths": { "type": "array", "items": { "type": "string" } }, "password": { "type": "string" }, "clear": { "type": "boolean" }, "eu_trusted_list": { "type": ["string", "boolean"] } }),
            &[],
        )),
        t("comment_mark", "Mark a comment with a checkmark", "Mark or unmark a comment with a checkmark (Acrobat: Mark with checkmark), recorded as a private reply. Undoable.").with(schema(
            comment_ref(json!({ "marked": { "type": "boolean", "description": "Default true." }, "author": { "type": "string" } })),
            &["doc"],
        )),
        t("comment_lock", "Lock a comment", "Lock or unlock a comment (Properties ▸ Locked). Locked comments can't be moved, resized, restyled or deleted; their text stays editable. Undoable.").with(schema(
            comment_ref(json!({ "locked": { "type": "boolean", "description": "Default true." } })),
            &["doc"],
        )),
        t("layer_set", "Show or hide a layer", "Show or hide a layer (optional content group), as the Layers panel's eye icon does. layer is its name as doc_info lists it (every layer with that name) or its 1-based position in that list. A view setting: page_render draws with it, and the file doesn't change. Returns every layer with its visibility.")
            .with(schema(
                json!({ "doc": doc(), "layer": { "type": ["string", "integer"], "description": "A layer name, or a 1-based position in doc_info's layers." }, "visible": { "type": "boolean" } }),
                &["doc", "layer", "visible"],
            )),
        t("comments_hide", "Hide all comments", "Hide or show every comment on the page (fields and links still draw). A view setting: the file doesn't change.")
            .cmd("comment.hide_all")
            .with(schema(json!({ "doc": doc(), "hidden": { "type": "boolean", "description": "Default true." } }), &["doc"])),
        t("view_reading_colors", "Set reading colours", "Set the document's reading colours (Acrobat's Replace Document Colors, in the Reading Options): solid text and line-art paints are remapped for readability and the page clears to the background colour in page_render. A view setting: the file doesn't change. mode is one of: off, black-on-white, white-on-black, yellow-on-black, green-on-black, or custom (which takes text and background as #RRGGBB). only_black maps only near-black paints (default false) and line_art also maps line-art paints (default true); both override the mode's preset. A flag that differs from the mode's preset default makes the returned mode read custom, because the resulting params no longer match any preset. Returns the resulting setting.")
            .cmd("a11y.reading_options")
            .with(schema(
                json!({
                    "doc": doc(),
                    "mode": { "type": "string", "enum": ["off", "black-on-white", "white-on-black", "yellow-on-black", "green-on-black", "custom"] },
                    "text": { "type": "string", "description": "With mode custom: the text colour, #RRGGBB." },
                    "background": { "type": "string", "description": "With mode custom: the background colour, #RRGGBB." },
                    "only_black": { "type": "boolean", "description": "Map only near-black paints. Default false." },
                    "line_art": { "type": "boolean", "description": "Also map line-art paints. Default true." },
                }),
                &["doc", "mode"],
            )),
        t("comments_summarize", "Summarize comments", "Make a PDF summarising every comment (number, author, type, date, text, replies), sorted by page, author, date or type.")
            .cmd("comment.summarize")
            .with(schema(
                json!({ "doc": doc(), "sort": { "type": "string", "enum": ["page", "author", "date", "type"] }, "out": save_out, "open": open }),
                &["doc"],
            )),
        t("comment_edit", "Edit a comment", "Change a comment's text, colour, opacity (the whole comment's, or its fill's and text's own), line width, font size (text box/typewriter/callout), fill (rectangle/oval/polygon/text box/callout; \"none\" removes it), border colour (`border_color`, text box/typewriter/callout; \"text\" gives it the text's colour again), rectangle (rectangle/oval/text box/stamp, or a callout's text box: its arrow point stays and its leader line re-attaches), position (`move` [dx, dy] in points) or shape (`points`: a line's two ends, the corners of connected lines, a polygon or a cloud, or a callout's arrow point and knee, as comment_list gives them), or, for a highlight, underline, strikethrough or squiggly underline, the text it marks (`find`: text on the page, the first match or every match with `all`; or `quads`), which extends or reduces it and keeps its colour and replies. Stamps keep their original appearance when resized. One undo step.").with(schema(
            comment_ref(json!({
                "contents": { "type": "string" },
                "color": color(),
                "opacity": { "type": "number", "minimum": 0, "maximum": 1, "description": "The whole comment's opacity: its fill and text drop opacities of their own." },
                "fill_opacity": { "type": "number", "minimum": 0, "maximum": 1, "description": "The fill's own opacity (rectangle, oval, polygon, cloud, text box, typewriter text, callout); the line or border keeps the comment's." },
                "text_opacity": { "type": "number", "minimum": 0, "maximum": 1, "description": "The text's own opacity (text box, typewriter text, callout)." },
                "width": { "type": "number", "minimum": 0 },
                "fill": { "type": "string", "description": "Interior colour of a rectangle, oval, polygon, text box or callout: #RRGGBB, a colour name, or \"none\" for no fill." },
                "border_color": { "type": "string", "description": "A text box's, typewriter text's or callout's border colour: #RRGGBB, a colour name, or \"text\" for the text's colour." },
                "border_shape": { "type": "string", "enum": ["rectangle", "oval", "circle"], "description": "A text box's or typewriter text's border shape: an oval or a circle goes around the text, which keeps its place." },
                "font_size": { "type": "number", "minimum": 1, "maximum": 400, "description": "Font size in points of a text box, typewriter text or callout; the box grows to hold the text." },
                "rect": { "type": "array", "items": { "type": "number" }, "minItems": 4, "maxItems": 4 },
                "move": point(),
                "points": { "type": "array", "items": point(), "minItems": 1, "description": "A line's two ends, every corner of connected lines, a polygon or a cloud, or a callout's arrow point and (optionally) knee, in page coordinates. A callout given its arrow point alone keeps the knee it has." },
                "find": { "type": "string", "description": "Highlight, underline, strikethrough or squiggly underline only: the text on the page (case-insensitive) it now marks, in place of what it marked." },
                "all": { "type": "boolean", "description": "With `find`: mark every match on the page, not just the first." },
                "quads": { "type": "array", "items": { "type": "array", "items": { "type": "number" }, "minItems": 8, "maxItems": 8 }, "description": "Highlight, underline, strikethrough or squiggly underline only: the text area it now marks, a quadrilateral per line, in page coordinates." },
            })),
            &["doc"],
        )),
        t("comment_image_preview", "Preview image signature layers", "Return a PNG of the page without the selected image signature/initials (layer=background, default), or its embedded image with alpha (layer=image; refused when the document's security doesn't allow copying). Includes the displayed rectangle, document rotation, image_rotation (how far clockwise the image is shown turned) and annotation opacity. Cache these layers for live placement/resizing; commit once with comment_edit. Does not change the document or undo history.")
            .ro().with(schema(comment_ref(json!({ "layer": { "type": "string", "enum": ["background", "image"], "default": "background" }, "dpi": { "type": "number", "minimum": 1, "maximum": 600, "default": 96 } })), &["doc"])),
        t("comment_delete", "Delete a comment", "Delete a comment with its pop-up and replies, or one reply (its id, or page and index, from comment_list) with its pop-up and the replies to it; the comment and its other replies stay. Undoable.").destructive().with(schema(comment_ref(json!({})), &["doc"])),
        t("comment_popup", "Open, close or move a comment's pop-up", "Open or close a comment's pop-up window (open), or move it (rect, in page view coordinates as comment_list reports). A comment without a pop-up gets one beside it. Text boxes, Fill & Sign marks and replies have none of their own. Undoable.")
            .with(schema(comment_ref(json!({
                "open": { "type": "boolean" },
                "rect": { "type": "array", "items": { "type": "number" }, "minItems": 4, "maxItems": 4 },
            })), &["doc"])),
        t(
            "comments_copy",
            "Copy comments",
            "The XFDF of these comments, each with its replies: what Copy puts on the clipboard. Paste it into this or another document with comments_paste. `comments`: [[page, index], …], 1-based as comment_list reports them.",
        )
        .ro()
        .with(schema(
            json!({
                "doc": doc(),
                "comments": { "type": "array", "items": { "type": "array", "items": { "type": "integer", "minimum": 1 }, "minItems": 2, "maxItems": 2 }, "minItems": 1 }
            }),
            &["doc", "comments"],
        )),
        t(
            "comments_paste",
            "Paste comments",
            "Add the comments of an XFDF text (from comments_copy) to `page` as new comments: copies under names of their own, so nothing in the document is replaced and pasting twice gives two sets; replies keep their copied parent. `at` [x, y] (points, origin at the top-left of the displayed page, y down, as comment_add takes them) puts the centre of the copies' bounding box there; without it they keep their positions. Undoable.",
        )
        .with(schema(json!({ "doc": doc(), "page": { "type": "integer", "minimum": 1 }, "xfdf": { "type": "string" }, "at": point() }), &["doc", "page", "xfdf"])),
        t(
            "doc_protect",
            "Protect with passwords",
            "Encrypt the document (applied by the next doc_save, a full rewrite). open_password is needed to open it. permissions_password is needed to change security and lifts the restrictions given by printing/changes/copy/accessibility; those restrictions (and their defaults) apply only when permissions_password is given. With open_password alone the document is encrypted and everything stays allowed, so passing a restriction without permissions_password is an error. Passwords are never echoed back. Undoable.",
        )
        .cmd("protect.password")
        .with(schema(
            json!({
                "doc": doc(),
                "open_password": { "type": "string", "minLength": 1, "description": "Required to open the document. On its own it restricts nothing." },
                "permissions_password": { "type": "string", "minLength": 1, "description": "Required to change security; enables printing/changes/copy/accessibility and their defaults." },
                "printing": { "type": "string", "enum": ["none", "low", "high"], "description": "Needs permissions_password. Default high." },
                "changes": { "type": "string", "enum": ["none", "pages", "fill-sign", "comment-fill-sign", "any-except-extract"], "description": "Needs permissions_password. Default none." },
                "copy": { "type": "boolean", "description": "Allow copying text and images (needs permissions_password; default false)." },
                "accessibility": { "type": "boolean", "description": "Allow screen readers to read the text (needs permissions_password; default true)." },
                "compatibility": { "type": "string", "enum": ["aes-256", "aes-128", "rc4-128", "rc4-40"], "description": "Default aes-256 (Acrobat X and later)." },
                "encrypt_metadata": { "type": "boolean", "description": "Default true." },
            }),
            &["doc"],
        )),
        t("doc_unprotect", "Remove security", "Remove password security (the document must have been opened with its permissions password, or have none). Applied by the next doc_save. Undoable.")
            .cmd("protect.remove")
            .destructive()
            .with(schema(json!({ "doc": doc() }), &["doc"])),
        t("page_replace", "Replace pages", "Replace the content of pages with pages of another PDF (same count). Links, comments, form fields and bookmarks on the original pages stay, as in Acrobat. Undoable.")
            .cmd("page.replace")
            .with(schema(json!({ "doc": doc(), "pages": pages("to replace"), "path": path_arg(), "from_pages": pages("of the other file, in order (default: its first pages)") }), &["doc", "pages", "path"])),
        t("page_duplicate", "Duplicate pages", "Insert copies of pages so the first copy becomes page `at`, or after the last of them when `at` is left out (fonts and images are shared, not copied). Undoable.")
            .cmd("page.duplicate")
            .with(schema(json!({ "doc": doc(), "pages": pages("to duplicate"), "at": { "type": "integer", "minimum": 1 } }), &["doc", "pages"])),
        t("page_templates", "List page templates", "The document's page templates (ISO 32000-2 §7.7.4: the name dictionary's /Templates, pages kept out of the document, then /Pages, named visible pages): each name, and whether it is hidden. A form's JavaScript adds pages from them (Template.spawn) or shows them (Template.hidden = false).")
            .ro()
            .with(schema(json!({ "doc": doc() }), &["doc"])),
        t("page_template_spawn", "Add a page from a template", "Insert a copy of page template `name` so it becomes page `at` (default: after the last page), as JavaScript's Template.spawn does. With rename (the default, as in Acrobat) the copy's fields are its own, named P<at-1>.<name>.<field>; with rename false they are more widgets of the template's fields and share their values. Undoable.")
            .with(schema(json!({ "doc": doc(), "name": { "type": "string" }, "at": { "type": "integer", "minimum": 1 }, "rename": { "type": "boolean" } }), &["doc", "name"])),
        t("page_template_set_hidden", "Show or hide a page template", "Show page template `name` (hidden false: its own page goes at the end of the document, with its fields) or hide it again (hidden true: the page leaves the document and is kept as a template), as JavaScript's Template.hidden does. Undoable.")
            .with(schema(json!({ "doc": doc(), "name": { "type": "string" }, "hidden": { "type": "boolean" } }), &["doc", "name", "hidden"])),
        t(
            "page_transition_set",
            "Set page transitions",
            "Set or remove the transition and display time pages play in a full-screen presentation (ISO 32000-2 §12.4.4; Acrobat's Organize ▸ Page Transitions). style: Split, Blinds, Box, Wipe, Dissolve, Glitter, R (replace, no effect), Fly, Push, Cover, Uncover or Fade, or none to remove the transition; duration in seconds (default 1); dimension horizontal/vertical (Split, Blinds); motion inward/outward (Split, Box, Fly); direction 0, 90, 180, 270, 315 or none (Wipe, Glitter, Fly, Cover, Uncover, Push); scale and opaque for Fly. display: seconds the page stays before advancing; left out, the page waits for the presenter. doc_info lists the result under transitions.",
        )
        .with(schema(
            json!({
                "doc": doc(),
                "pages": pages("to change (default: all)"),
                "style": { "type": "string", "enum": ["none", "Split", "Blinds", "Box", "Wipe", "Dissolve", "Glitter", "R", "Fly", "Push", "Cover", "Uncover", "Fade"] },
                "duration": { "type": "number", "minimum": 0 },
                "dimension": { "type": "string", "enum": ["horizontal", "vertical"] },
                "motion": { "type": "string", "enum": ["inward", "outward"] },
                "direction": { "description": "0, 90, 180, 270, 315 or \"none\"" },
                "scale": { "type": "number", "exclusiveMinimum": 0 },
                "opaque": { "type": "boolean" },
                "display": { "type": "number", "minimum": 0 },
            }),
            &["doc"],
        )),
        t(
            "page_set_box",
            "Set page boxes / crop",
            "Set a page box (crop by default; also trim, bleed, art, media) on pages: either margins from the media box [left, bottom, right, top] in default user-space units of the unrotated page (not points when the page has /UserUnit), or an absolute rect in points from the top-left of the displayed page. Omit both to reset the box to its default. Undoable. With box media, the result also lists boxes_outside: each crop, bleed, trim or art box on the changed pages that the new media box does not contain ({page, box, rect_user_space}). They are left as stored; viewers cut them to the media box, or show the crop box when none of one is left inside it. If the new media box could not be checked, boxes_outside_error says why instead (the box is set).",
        )
        .cmd("page.boxes")
        .with(schema(
            json!({
                "doc": doc(),
                "pages": pages("to change (default: all)"),
                "box": { "type": "string", "enum": ["crop", "trim", "bleed", "art", "media"] },
                "margins": { "type": "array", "items": { "type": "number", "minimum": 0 }, "minItems": 4, "maxItems": 4 },
                "rect": { "type": "array", "items": { "type": "number" }, "minItems": 4, "maxItems": 4 },
            }),
            &["doc"],
        )),
        t(
            "page_scale",
            "Scale pages to a size",
            "Scale page contents to a new page size in points: fit (default) shrinks or enlarges the visible page to fit inside the size, centred; fill covers the size, and what overflows is clipped from view but stays in the PDF: it is not deleted or redacted. orientation match (default) turns the size to the page's own orientation as displayed; exact uses it as given. Comments, links, destinations and measuring scales move with the content; geospatial measures are left as they were, and what the scaling left so is listed in the result's repairs. Limits, also listed in the result's notes: content that pops more graphics states than it pushes can escape the scaling, and thumbnails are not rescaled. Undoable.",
        )
        .cmd("page.scale")
        .with(schema(
            json!({
                "doc": doc(),
                "pages": pages("to scale (default: all)"),
                "width": { "type": "number", "minimum": 1 },
                "height": { "type": "number", "minimum": 1 },
                "mode": { "type": "string", "enum": ["fit", "fill"] },
                "orientation": { "type": "string", "enum": ["match", "exact"] },
                "shared_measures": {
                    "description": "What scaled pages use for a measuring scale that pages left as they are also use: \"split\" (default) gives them a rescaled copy of their own; a list of { measure, use } object references, each a match page_scale_shared_measures lists, points them at that existing scale instead. A use is checked as the list checks its matches, so one that reads as the rescaled copy is taken even when the list stopped before it (matches_complete false); one that does not is refused, with nothing changed.",
                    "oneOf": [
                        { "type": "string", "enum": ["split"] },
                        { "type": "array", "items": { "type": "object", "properties": { "measure": obj_ref(), "use": obj_ref() }, "required": ["measure", "use"], "additionalProperties": false } }
                    ]
                },
            }),
            &["doc", "width", "height"],
        )),
        t(
            "page_scale_shared_measures",
            "List measuring scales a scaling would share",
            "Before page_scale: the measuring scales (rectilinear /Measure dictionaries) that scaling these pages to this size would rescale on some pages while pages left as they are keep using them. Each lists its object reference, ratio, the pages scaled, the pages kept (1-based; the first 20, with kept_count giving them all), the scale factor (null when the pages are scaled by different amounts) and matches: other scales in the document, used by pages left as they are, that read as the rescaled copy to within rounding (same units, origin and number formats, every other factor equal, and the first factor close enough that a length up to 1000 user-space units, and an area up to its square, moves by at most half the step its coordinate, distance and area formats show, so a reading on a rounding boundary can show one step apart; at most 32 per scale, each with its first 20 pages and page_count; matches_complete is false when the search stopped early, at 32 or at its comparison budget, and a scale not listed may then still match). Pages, a size or measuring scales page_scale would refuse are refused here too; the document's security is not checked here (page_scale needs permission to change both the document and its comments). Pass a match to page_scale's shared_measures to reuse it; references hold until the document is next edited or saved. Read-only.",
        )
        .ro()
        .cmd("page.scale")
        .with(schema(
            json!({
                "doc": doc(),
                "pages": pages("to scale (default: all)"),
                "width": { "type": "number", "minimum": 1 },
                "height": { "type": "number", "minimum": 1 },
                "mode": { "type": "string", "enum": ["fit", "fill"] },
                "orientation": { "type": "string", "enum": ["match", "exact"] },
            }),
            &["doc", "width", "height"],
        )),
        t(
            "doc_header_footer",
            "Add header and footer",
            "Add a header and/or footer to pages. Text boxes: header_left/center/right, footer_left/center/right. Tokens: <<1>> page number, <<n>> page count, <<1 of n>>, <<Page 1 of n>>, <<1/n>>, dates <<m/d/yyyy>> <<yyyy-mm-dd>> <<mmmm d, yyyy>> <<dd.mm.yyyy>> (and more), Bates <<Bates Number#6#1#PREFIX#SUFFIX>>. shrink: true scales the page content down evenly into the room the header and footer leave free, so they don't cover it. font: Helvetica (default), Times or Courier; Thai is drawn from PdfCraft's built-in Thai face beside it (a build without one refuses it). replace: true swaps out every one on those pages. update: an id from doc_header_footers changes that one alone, on its own pages unless pages is given; settings left out go back to their defaults, and the result lists them again (the changed one under a new id). Undoable.",
        )
        .cmd("edit.header_footer")
        .with(schema(
            json!({
                "doc": doc(),
                "pages": pages("to mark (default: all)"),
                "update": { "type": "string", "minLength": 1, "description": "The id doc_header_footers lists for the header and footer to change; refused once that one has been changed or removed. Not with replace." },
                "header_left": { "type": "string" }, "header_center": { "type": "string" }, "header_right": { "type": "string" },
                "footer_left": { "type": "string" }, "footer_center": { "type": "string" }, "footer_right": { "type": "string" },
                "font": { "type": "string", "enum": ["Helvetica", "Times", "Courier"] },
                "font_size": { "type": "number", "exclusiveMinimum": 0 },
                "color": { "type": "string", "description": "#RRGGBB or a colour name." },
                "margins": { "type": "array", "items": { "type": "number", "minimum": 0 }, "minItems": 4, "maxItems": 4, "description": "Top, bottom, left, right in points (default 36, 36, 72, 72)." },
                "start_number": { "type": "integer", "minimum": 1 },
                "shrink": { "type": "boolean", "description": "Shrink the page content so the header and footer don't cover it (default false)." },
                "replace": { "type": "boolean" },
            }),
            &["doc"],
        )),
        t("doc_watermark", "Add watermark", "Add a watermark to pages: text, or a picture from `file` (an image, or page `file_page` of a PDF) at `scale` of the page (default 0.5); rotated (degrees counter-clockwise, default 45), semi-transparent (opacity 0–1, default 0.5), text fitted to the page unless font_size is given (Thai drawn from PdfCraft's built-in Thai face; a build without one refuses it), on top unless behind: true; moved from the page centre by `offset_x` (right) and `offset_y` (up) points (default 0). replace: true swaps out existing ones. Undoable.")
            .cmd("edit.watermark")
            .with(schema(
                json!({
                    "doc": doc(),
                    "pages": pages("to mark (default: all)"),
                    "text": { "type": "string", "minLength": 1 },
                    "file": { "type": "string" },
                    "file_page": { "type": "integer", "minimum": 1 },
                    "scale": { "type": "number", "exclusiveMinimum": 0, "maximum": 1 },
                    "font_size": { "type": "number", "exclusiveMinimum": 0 },
                    "color": { "type": "string" },
                    "opacity": { "type": "number", "minimum": 0, "maximum": 1 },
                    "rotation": { "type": "number" },
                    "behind": { "type": "boolean" },
                    "offset_x": { "type": "number", "description": "Points right of the page centre (negative: left)." },
                    "offset_y": { "type": "number", "description": "Points above the page centre (negative: below)." },
                    "replace": { "type": "boolean" },
                }),
                &["doc"],
            )),
        t("doc_background", "Add background", "Fill page backgrounds with a colour, or a picture from `file` (an image, or page `file_page` of a PDF) fitted at `scale` (default 1), behind the content. A page that paints its own opaque white backdrop would hide it, so that backdrop is replaced unless replace_backdrop is false (removing the background turns it back on where that is still safe, and doc_remove_marks warns about the pages where it isn't); a scanned page's picture still hides it (doc_backdrops lists both). Undoable.")
            .cmd("edit.background")
            .with(schema(
                json!({ "doc": doc(), "pages": pages("to fill (default: all)"), "color": { "type": "string" }, "file": { "type": "string" }, "file_page": { "type": "integer", "minimum": 1 }, "scale": { "type": "number", "exclusiveMinimum": 0, "maximum": 1 }, "opacity": { "type": "number", "minimum": 0, "maximum": 1 }, "replace": { "type": "boolean" }, "replace_backdrop": { "type": "boolean", "description": "Replace a white backdrop the page paints itself, which would hide the background. Default true." } }),
                &["doc"],
            )),
        t("doc_printer_marks", "Add printer marks", "Print production: trim marks, bleed marks (dashed, at the bleed box), registration targets, colour bars and a page-information line (label, page n of N, date) drawn outside the trim box as a removable page mark, in registration colour (Separation All, so on every plate) except the process-ink colour bars; the page is widened by make_room points a side when the marks would fall outside it (the trim box stays). replace (default true) replaces marks added before. Undoable; doc_remove_marks kind printer_marks takes them off.")
            .cmd("prepress.marks")
            .with(schema(
                json!({
                    "doc": doc(), "pages": pages("the pages to mark (default all)"),
                    "trim": { "type": "boolean" }, "bleed": { "type": "boolean" }, "registration": { "type": "boolean" }, "color_bars": { "type": "boolean" }, "page_info": { "type": "boolean" },
                    "line_weight": { "type": "number", "minimum": 0.1, "maximum": 4, "description": "Points (Acrobat offers 0.25, 0.5 and 1)." },
                    "make_room": { "type": "number", "maximum": 288, "description": "Points to widen the page by on each side when needed (default 36); negative leaves the page as it is." },
                    "label": { "type": "string", "description": "The page-information line's label (default: the file's name)." },
                    "date": { "type": "string", "description": "The page-information line's date (default: today)." },
                    "replace": { "type": "boolean" },
                }),
                &["doc"],
            )),
        t("doc_backdrops", "List page backdrops", "Pages that paint their own backdrop, which hides a background added behind the content: `fill` (an opaque white fill doc_background can replace) or `image` (a page-sized picture, e.g. a scan, that still hides it). Pages are 1-based; pages without one are left out.")
            .ro()
            .cmd("edit.background")
            .with(schema(json!({ "doc": doc(), "pages": pages("to check (default: all)") }), &["doc"])),
        // No command: edit.header_footer.update changes the document, and this only lists.
        t("doc_header_footers", "List headers and footers", "The headers and footers in the document, each with an `id` for doc_header_footer's `update`, its 1-based `pages` and the `text` of its boxes, tokens unexpanded (left out, with `text_withheld`, when the document does not allow copying). Lists those PdfCraft recorded settings for, in page order; older ones and other tools' are left out. An id names its header and footer wherever it moves and whatever else changes, until that one is changed or removed (or PdfCraft restarts); an update with it after that is refused, even once one with the same settings is added again (that one gets a new id).")
            .ro()
            .with(schema(json!({ "doc": doc() }), &["doc"])),
        t("doc_remove_marks", "Remove header & footer, Bates numbering, watermark, background or printer marks", "Remove every header and footer, watermark, background or printer marks PdfCraft (or a compatible tool) added. kind bates removes only the headers and footers marked as drawing Bates numbers (doc_header_footer with a Bates token, doc_bates_multi), leaving other headers and footers, but it takes the shrink the Bates numbers made room for, so a header kept from the same call can sit over full-size content, and a box holding both text and a Bates token goes whole; Bates numbers without that marker stay. Kind header_footer removes the ones PdfCraft (or a compatible tool) added as headers and footers before it marked them; Bates numbers drawn as ordinary page content (by other tools) stay under every kind. Undoable.")
            .destructive()
            .with(schema(json!({ "doc": doc(), "kind": { "type": "string", "enum": ["header_footer", "bates", "watermark", "background", "printer_marks"] } }), &["doc", "kind"])),
        t("doc_export_images", "Export pages as images", "Write pages as PNG, JPEG or TIFF files (`<name>_page_<n>.png|jpg|tif`) into a folder, at a resolution (default 150 dpi). JPEG and TIFF are flattened onto white paper. A page too large for the renderer at that resolution is drawn at the most it allows, listed in `lower_dpi` ({page, dpi}). Includes unsaved edits.")
            .cmd("export.image")
            .with(schema(
                json!({
                    "doc": doc(),
                    "folder": { "type": "string" },
                    "format": { "type": "string", "enum": ["png", "jpeg", "tiff"] },
                    "quality": { "type": "integer", "minimum": 1, "maximum": 100, "description": "JPEG quality (default 85)." },
                    "dpi": { "type": "number", "minimum": 18, "maximum": 1200 },
                    "pages": pages("to export (default: all)"),
                }),
                &["doc", "folder"],
            )),
        t("accessibility_autotag_preview", "Preview automatic tags", "Propose paragraph and heading tags for visible text blocks on one page. Returns page bounds, tentative roles and reasons. Does not change the PDF or claim accessibility compliance. Images, tables, lists, annotations and existing structure require separate review.")
            .ro()
            .with(schema(json!({ "doc": doc(), "page": { "type": "integer", "minimum": 1 } }), &["doc", "page"])),
        t("accessibility_autotag_apply", "Automatically tag text-only PDF", "Write marked content, a Document structure element, heading and paragraph tags and a parent tree for every text object in an untagged, text-only PDF. Text repeating at the top or bottom of most pages (running headers, footers and page numbers) is marked as pagination artifacts instead and listed in running_text. Refuses graphics, images, annotations, forms, existing tags and malformed streams before changing anything. Review all resulting roles; this does not certify accessibility. Undoable.")
            .with(schema(json!({ "doc": doc() }), &["doc"])),
        t("accessibility_autotag_form_fields", "Tag form fields", "Write `/Form` tags, widget structure-parent keys, and a parent tree for all page widgets in an untagged AcroForm. Existing tag trees are refused for review. Text, figures, links, and other content are not tagged.")
            .cmd("a11y.autotag_fields")
            .with(schema(json!({ "doc": doc() }), &["doc"])),
        t("accessibility_check", "Check for accessibility", "Run the Accessibility Checker's full check (32 rules in 7 categories: document, page_content, forms, alternate_text, tables, lists, headings). Each rule is passed, failed (with findings and pages), manual (needs a person) or skipped. Findings on locatable figures, annotations and form widgets include bbox_user_space in PDF coordinates. Colour contrast is off unless all is true; rules (ids such as tagged-pdf, figures-alt-text) or categories narrow the check; pages limit the page rules.")
            .ro()
            .cmd("a11y.check")
            .with(schema(
                json!({
                    "doc": doc(),
                    "rules": { "type": "array", "items": { "type": "string" } },
                    "categories": { "type": "array", "items": { "type": "string", "enum": ["document", "page_content", "forms", "alternate_text", "tables", "lists", "headings"] } },
                    "all": { "type": "boolean", "description": "Include rules that are off by default (colour contrast)." },
                    "pages": pages("for the page rules (default: all)"),
                }),
                &["doc"],
            )),
        t("accessibility_find_untagged", "Find untagged content", "Find untagged painted page content, annotations, and form widgets. This focused check does not modify the PDF or claim that its other accessibility rules pass.")
            .ro()
            .cmd("a11y.find_untagged")
            .with(schema(json!({ "doc": doc(), "pages": pages("to search (default: all)") }), &["doc"])),
        t("accessibility_report", "Accessibility report", "Run the full check and write the accessibility report (HTML) to path; returns the results too. Takes the same options as accessibility_check.")
            .destructive()
            .cmd("a11y.report")
            .with(schema(
                json!({
                    "doc": doc(),
                    "path": { "type": "string" },
                    "rules": { "type": "array", "items": { "type": "string" } },
                    "categories": { "type": "array", "items": { "type": "string" } },
                    "all": { "type": "boolean" },
                    "pages": pages("for the page rules (default: all)"),
                }),
                &["doc", "path"],
            )),
        t("accessibility_review_record", "Accessibility review record", "Compare the same accessibility rules on two open versions of a PDF and write a JSON record to path. Includes document SHA-256 hashes, before/after rule statuses and finding counts, changed rules, and rules still needing review. Does not change either PDF or claim accessibility compliance. Open the original and edited copies as separate documents.")
            .destructive()
            .with(schema(
                json!({
                    "before": doc(),
                    "after": doc(),
                    "path": { "type": "string" },
                    "all": { "type": "boolean", "description": "Include rules that are off by default (colour contrast)." },
                }),
                &["before", "after", "path"],
            )),
        t("accessibility_review_save", "Save accessibility review decisions", "Write a local JSON sidecar for an open PDF with rule-level human review decisions. The sidecar records the PDF SHA-256; replacing one tied to different bytes requires replace: true. Does not change the PDF or assert compliance.")
            .destructive()
            .with(schema(json!({ "doc": doc(), "path": { "type": "string" }, "decisions": { "type": "array", "items": { "type": "object", "properties": { "rule": { "type": "string" }, "decision": { "type": "string", "enum": ["accepted", "needs_work", "skipped"] }, "page": { "type": "integer", "minimum": 1 }, "note": { "type": "string" } }, "required": ["rule", "decision"], "additionalProperties": false } }, "replace": { "type": "boolean" } }), &["doc", "path", "decisions"])),
        t("accessibility_review_load", "Open accessibility review decisions", "Read a local review sidecar only when its recorded SHA-256 matches the open PDF. Returns the decisions without changing the PDF.")
            .ro()
            .with(schema(json!({ "doc": doc(), "path": { "type": "string" } }), &["doc", "path"])),
        t("accessibility_review_html", "Accessibility review summary", "Compare two open versions of a PDF and write a self-contained HTML summary of the same evidence as accessibility_review_record: document hashes, outcome counts, rule changes, and rules still requiring review. Does not change either PDF or claim accessibility compliance.")
            .destructive()
            .with(schema(
                json!({
                    "before": doc(),
                    "after": doc(),
                    "path": { "type": "string" },
                    "all": { "type": "boolean", "description": "Include rules that are off by default (colour contrast)." },
                }),
                &["before", "after", "path"],
            )),
        t("accessibility_fix", "Fix an accessibility problem", "Apply the checker's automatic fix for a rule: primary-language (value: the language, e.g. en-US), title (value: the title; default the current title or file name; also shows it in the title bar) or tab-order (every page tabs in structure order). Returns the rule's new status. Undoable.")
            .with(schema(json!({ "doc": doc(), "rule": { "type": "string", "enum": ["primary-language", "title", "tab-order"] }, "value": { "type": "string" } }), &["doc", "rule"])),
        t("accessibility_figures", "List figures", "The tagged figures (Figure elements, through the role map) in document order: figure number, page, alternate text and where the figure is drawn (top-left-origin points).")
            .ro()
            .cmd("a11y.alt_text")
            .with(schema(json!({ "doc": doc() }), &["doc"])),
        t("accessibility_set_alt", "Set alternate text", "Set a figure's alternate text (alt; empty or omitted clears it), or mark it decorative (decorative: true: its content becomes an artifact and the figure leaves the tags). Content a form XObject holds (a marked-content reference with /Stm) is changed in that form. Decorative actions reject annotation or object references, invalid content references (including a /Stm that names no form XObject), and tags with structure children before changing the document. figure is a number from accessibility_figures. Returns the figures. Undoable.")
            .cmd("a11y.alt_text")
            .with(schema(json!({ "doc": doc(), "figure": { "type": "integer", "minimum": 1 }, "alt": { "type": "string" }, "decorative": { "type": "boolean" } }), &["doc", "figure"])),
        t("accessibility_tags", "List structure tags", "List reachable indirect structure tags in document order with PDF object number, generation, nearest indirect parent, depth, page, type, title, actual text, alternate text, language, a table's summary and a header cell's scope, one page at a time: count is how many tags match, next the offset of the following page (null at the end). types, pages and max_depth keep only some tags. Inline tag dictionaries have no stable object reference and are not listed.")
            .ro()
            .cmd("a11y.tags")
            .with(schema(
                json!({
                    "doc": doc(),
                    "offset": { "type": "integer", "minimum": 0, "description": "Where the page starts, counted from 0 (the previous page's next)" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 1000, "description": "Tags in the page (default 200)" },
                    "types": { "type": "array", "items": { "type": "string" }, "description": "Only tags of these types, as listed in type (such as H1, H2, Table)" },
                    "pages": { "type": "array", "items": { "type": "integer", "minimum": 1 }, "description": "Only tags on these pages" },
                    "max_depth": { "type": "integer", "minimum": 0, "description": "Only tags at most this deep (0 = top level)" }
                }),
                &["doc"],
            )),
        t("accessibility_tag_content", "List tag content", "List the marked-content references directly owned by one reachable indirect structure tag, including page, MCID and extracted text. stream is the form XObject (object and generation) whose content holds the mark and numbers its MCIDs on its own, or null for the page's content. stream_unreadable is true when the mark's /Stm is not a reference or names no form XObject (such as another page's content stream), so the stream holding its content cannot be found: stream is then null and text empty.")
            .ro()
            .cmd("a11y.tags")
            .with(schema(json!({ "doc": doc(), "object": { "type": "integer", "minimum": 1 }, "generation": { "type": "integer", "minimum": 0, "maximum": 65535 } }), &["doc", "object", "generation"])),
        t("accessibility_set_tag_property", "Edit tag property", "Set or clear one property of a reachable indirect structure tag. Use object and generation from accessibility_tags. Properties: type, title, actual_text, alternate_text, language, summary (Table tags: the table's Summary attribute), scope (TH tags: Row, Column or Both). Summary and scope are written in the tag's Table attribute object (/A, /O /Table); the role map decides a tag's type. Empty or omitted value clears text properties, summary and scope; type requires a nonempty PDF name. Undoable.")
            .with(schema(json!({
                "doc": doc(), "object": { "type": "integer", "minimum": 1 },
                "generation": { "type": "integer", "minimum": 0, "maximum": 65535 },
                "property": { "type": "string", "enum": ["type", "title", "actual_text", "alternate_text", "language", "summary", "scope"] },
                "value": { "type": "string" },
            }), &["doc", "object", "generation", "property"])),
        t("accessibility_mark_tag_artifact", "Mark tag content as artifact", "Mark a reachable leaf structure tag's direct marked content as an artifact and remove the tag from the reading structure. Content a form XObject holds (a marked-content reference with /Stm) is changed in that form. Use object and generation from accessibility_tags. Annotation or object references, invalid content references, and structure children are rejected before changing the document. Tags with no direct marked content, content not found on its page or in its form, or content that a damaged or undecodable content stream may hide or change are also rejected. Undoable.")
            .with(schema(json!({
                "doc": doc(), "object": { "type": "integer", "minimum": 1 },
                "generation": { "type": "integer", "minimum": 0, "maximum": 65535 },
            }), &["doc", "object", "generation"])),
        t("accessibility_mark_untagged_artifact", "Mark untagged content as artifacts", "On each tagged page (one with /StructParents or content the structure tree claims), wrap painted content that is neither in claimed marked content nor an artifact in /Artifact marked content, so the page passes the tagged-content rule. This treats that content as decorative and hides it from assistive technology: tag anything that carries meaning instead. Pages without tags, or with damaged, unreadable or unpaired content, are skipped with a reason; marked content whose MCID the tree doesn't claim, forms holding MCID-marked content beside unmarked content, and paths built in one content stream and ended in the next are left and reported in notes. Images and forms with /StructParent are structure content and are never enclosed. Annotation appearances aren't touched and aren't reported. Only content streams that change are rewritten. One undo step. Returns the pages marked (1-based), the counts, the pages skipped, the notes and the document summary under document.")
            .with(schema(json!({ "doc": doc(), "pages": pages("to mark (default: all)") }), &["doc"])),
        t("accessibility_layout_table_to_blocks", "Change layout table to blocks", "Turn a table used only for layout (label and value pairs, a letterhead grid) into plain blocks in one step: the Table tag, its THead/TBody/TFoot and TR tags become Div, its TH, TD and Caption tags P (Div when they hold tags of their own). Content, reading order and the tags inside cells stay; a table nested in a cell stays a table; Table attributes (Summary, Scope, spans) are removed, other attributes kept. The tag's type must be Table after the role map; use object and generation from accessibility_tags. Undoable. Returns the tags as accessibility_tags does.")
            .with(schema(json!({
                "doc": doc(), "object": { "type": "integer", "minimum": 1 },
                "generation": { "type": "integer", "minimum": 0, "maximum": 65535 },
            }), &["doc", "object", "generation"])),
        t("accessibility_move_tag", "Move structure tag", "Move a reachable indirect structure tag before or after a direct sibling in their parent's /K array, changing tagged reading order without changing page appearance. Use object and generation values from accessibility_tags. Rejects distinct parents, duplicate references and positions that are already current. Undoable.")
            .with(schema(json!({
                "doc": doc(), "object": { "type": "integer", "minimum": 1 },
                "generation": { "type": "integer", "minimum": 0, "maximum": 65535 },
                "anchor": { "type": "integer", "minimum": 1 },
                "anchor_generation": { "type": "integer", "minimum": 0, "maximum": 65535 },
                "placement": { "type": "string", "enum": ["before", "after"] },
            }), &["doc", "object", "generation", "anchor", "anchor_generation", "placement"])),
        t("form_merge_data", "Merge data files into spreadsheet", "Collect the field values of form data files (FDF, XFDF) or filled-in PDF forms into one CSV file at path: a column per field name, a row per file. Returns the row and column counts.")
            .cmd("form.merge_data")
            .with(schema(json!({ "paths": { "type": "array", "items": { "type": "string" }, "minItems": 1 }, "path": { "type": "string" } }), &["paths", "path"])),
        t("js_run", "Run JavaScript", "Run Acrobat JavaScript in the document, as the JavaScript console does (or as push button `field`'s Mouse Up script when field is given; on a laid-out XFA form, `field` runs that button's XFA click script instead, JavaScript or FormCalc, which can add and remove rows and show or hide subforms). The form object model is available: this/getField, event, app, util, console, display, color, and the document-level scripts (except the PDF container scripts when XFA layout is active; they remain available through js_document_scripts). Field changes and resetForm are applied as one undoable step; returns the script's and subsequent field scripts' alerts (each with its message, title, icon and buttons, in order; popups, responses and message boxes take the ordered answers (on an XFA button only its message boxes do, xfa.host.messageBox, $host.messageBox and app.alert; its xfa.host.response and app.response return null and take none), each message box returning the button answered (1 OK, 2 Cancel, 3 No, 4 Yes); missing replies cancel input or give the message box's safe default: OK alone 1, Yes/No 3, otherwise 2), console output, requests (print, page, url, submit, attachment), error, and the errors of document-level scripts that failed (the rest still ran), plus warnings from applying the changes.")
            .cmd("tools.js_console")
            .with(schema(
                json!({ "doc": doc(), "script": { "type": "string" }, "field": { "type": "string", "description": "Run as this button's Mouse Up event." }, "field_id": {"type":"integer","minimum":0,"maximum":281474976710655u64,"description":"Optional exact field identity from form_fields; requires matching field name and is scoped to this document."}, "answers": {"type":"array","maxItems":32,"items":{"type":["string","null"],"maxLength":4096},"description":"Ordered popup, response and message box answers (every message box takes one, OK-only ones too; an XFA button's responses take none; \"1\" OK, \"2\" Cancel, \"3\" No, \"4\" Yes); strings are limited to 4096 UTF-8 bytes at runtime; null cancels a popup or response, and selects a message box's default (OK, Cancel or No, by button set)."} }),
                &["doc", "script"],
            )),
        t(
            "js_event",
            "Run a field's pointer or focus script",
            "Run the JavaScript action widget `widget` of AcroForm field `field` has for `event`, as when the pointer enters (mouse_enter), leaves (mouse_exit), presses (mouse_down) or releases (mouse_up) it, or it gains (on_focus) or loses (on_blur) the focus, in the document's script realm (variables document scripts and earlier scripts left are kept), with event.name Mouse Enter, Mouse Exit, Mouse Down, Mouse Up, Focus or Blur. Nothing runs when the widget has no JavaScript for that event, JavaScript is off, or the form is a laid-out XFA form (use form_focus and js_run there). What it changes is one undoable edit. Pointer-over and focus scripts run unasked in a viewer, so their requests to print, open Save As or show a panel are dropped (noted on the console); mouse_down and mouse_up keep them. Returns changed, and the script's alerts, console output, requests and errors.",
        )
        .with(schema(
            json!({
                "doc": doc(),
                "field": { "type": "string", "description": "Field name (from form_fields)." },
                "event": { "type": "string", "enum": ["mouse_enter", "mouse_exit", "mouse_down", "mouse_up", "on_focus", "on_blur"] },
                "field_id": {"type":"integer","minimum":0,"maximum":281474976710655u64,"description":"Optional exact field identity from form_fields: of fields sharing the name, the one to run."},
                "widget": { "type": "integer", "minimum": 1, "description": "Widget of the field (1-based, default 1): a radio button of the group, or a copy of the field." },
            }),
            &["doc", "field", "event"],
        )),
        t("js_page", "Run page actions", "Read the document at `page`, as the viewer does when that page becomes the one being read: the actions the page it was at runs as it closes, then this page's open actions (its own, and its annotations' page-open and page-visible actions, which start an animation made with the LaTeX animate package), in the document's JavaScript context, which buttons, the console and timers share. Fields the actions show or hide change only how the document is shown, and page_render draws them so; values they change are applied as one undoable step. Returns the actions' alerts, console output, requests and errors, the pages showing a field they showed or hid, and when the next timer falls due on the script clock (js_advance moves it).")
            .with(schema(json!({ "doc": doc(), "page": { "type": "integer", "minimum": 1 } }), &["doc", "page"])),
        t("js_advance", "Advance the script clock", "Move the document's script clock on by `ms` milliseconds and run the timers its scripts set (app.setInterval, app.setTimeOut) as they fall due on the way, in order, as the viewer runs them over time: an animation shows its next frames. Fields timers show or hide change only how the document is shown, and page_render draws them so. A timer's alerts and requests go to its console output instead. Returns how many timers ran, their console output and errors, the pages showing a field they showed or hid, the clock, and when the next timer falls due.")
            .with(schema(json!({ "doc": doc(), "ms": { "type": "number", "minimum": 0, "maximum": 3600000 } }), &["doc", "ms"])),
        t("js_document_scripts", "Document JavaScripts", "List the document-level JavaScripts (name and source), which define functions field scripts use.")
            .ro()
            .cmd("tools.document_js")
            .with(schema(json!({ "doc": doc() }), &["doc"])),
        t("js_set_document_script", "Edit a document JavaScript", "Add or replace the document-level JavaScript `name` with `script`, or delete it (script omitted). Undoable.")
            .cmd("tools.document_js")
            .with(schema(json!({ "doc": doc(), "name": { "type": "string", "minLength": 1 }, "script": { "type": "string" } }), &["doc", "name"])),
        t("form_set_script", "Set a field's JavaScript", "Field Properties ▸ Run custom script: set field's JavaScript for event keystroke, format, validate or calculate (the field's actions; calculated fields join the calculation order) or mouse_up (a button's action). Omit script to remove it. The scripts use Acrobat's object model (event.value, event.rc, getField, util.printf, …) and run when the field changes. Undoable.")
            .cmd("form.prepare")
            .with(schema(
                json!({ "doc": doc(), "field": { "type": "string" }, "event": { "type": "string", "enum": ["keystroke", "format", "validate", "calculate", "mouse_up"] }, "script": { "type": "string" } }),
                &["doc", "field", "event"],
            )),
        t("doc_export_office", "Export to Word, PowerPoint, HTML, RTF or Markdown", "Export a PDF ▸ Word (.docx), PowerPoint (.pptx, one slide per page), HTML (.html, one file with images inline), RTF (.rtf) or Markdown (.md or .markdown: pipe tables, images left out), chosen by path's extension: text, headings, bold and italic. HTML uses rich styling by default; set html_mode to simple for CSS-free headings, paragraphs, emphasis and tables. Simple HTML keeps text and inline images but omits colour and layout styling. Word uses inferred tables, bordered only along the grid lines the page draws, and positioned editable shapes on pages with artwork, rotated or large text; each source page retains its size. Font matching and vector graphics remain limited. Export reads forms 50 deep and up to 50 000 a page, counting forms the page draws itself. Pages that go past either limit, or that have pictures past what one export may hold or decode, are listed in truncated_pages, with a warning; what was left out is missing.")
            .cmd("export.docx")
            .with(schema(json!({ "doc": doc(), "path": { "type": "string" }, "html_mode": { "type": "string", "enum": ["rich", "simple"], "default": "rich" } }), &["doc", "path"])),
        t("pdfa_verify", "Verify PDF/A", "Standards ▸ Verify PDF/A compliance: the PDF/A-2b or 3b rules the document breaks (ISO 19005 clause, message, page, whether Save as PDF/A can fix it), plus what it declares. Fails, rather than reporting compliant, on a document whose objects could not be read.")
            .ro()
            .cmd("standards.pdfa")
            .with(schema(json!({ "doc": doc(), "level": { "type": "string", "enum": ["2b", "3b"], "description": "Default 2b." } }), &["doc"])),
        t("print_readiness", "Print readiness", "Verification only. Reports effective image resolution where each image is drawn (not against the page size), page boxes and bleed past the trim, output intents, fonts that are not embedded, the PDF/A-2b structural result, and the first page whose drawing turns overprint on (or that this isn't proven when the bounded walk stopped short). Does not modify the document, embed fonts, invent a press profile, or check PDF/X. Fails, rather than reporting a clean result, on a document whose objects could not be read.")
            .ro()
            .with(schema(json!({ "doc": doc() }), &["doc"])),
        t("print_inks", "List inks", "Read only. Every ink a Separation or DeviceN colour space names: its name, whether it is a process ink (Cyan, Magenta, Yellow, Black), the family of each alternate space it is defined with (more than one means the definitions disagree), and the 1-based pages whose resources, forms, patterns, Type 3 fonts or annotation appearances name it. A page counts whether or not its content paints with the ink; an ink no page draws from has no pages. All and None aren't inks. A name's # and any bytes that aren't UTF-8 are written #XX, as in a PDF name. At most 1024 spot inks are listed, the rest counted in dropped; a process ink that is named is always listed, as the limit counts only spot inks. complete is false when a walk stopped at a limit (its allowance, its depth, more than 16 alternates for one ink, or a DeviceN space naming more than 32 colorants, past which its names aren't read); it covers the pages the page tree yields, and a reference to a missing object counts as empty.")
            .ro()
            .with(schema(json!({ "doc": doc() }), &["doc"])),
        t("pdfa_convert", "Save as PDF/A", "Standards ▸ Save as PDF/A: fix what can be fixed for PDF/A-2b or 3b (XMP identification and metadata, an sRGB output intent, forbidden actions and JavaScript, annotation print flags, image interpolation, encryption, the file header, the file identifier). Returns what was fixed and what remains (e.g. fonts that aren't embedded). Conversion adds a PDF/A identification only when nothing remains: with problems left, a file keeps the identification it already had, and a warning says which. Undoable; save the document to keep it.")
            .cmd("standards.pdfa")
            .with(schema(json!({ "doc": doc(), "level": { "type": "string", "enum": ["2b", "3b"] } }), &["doc"])),
        t("standards_remove_id", "Remove PDF/A or PDF/X identification", "Remove what identifies the document as PDF/A (its pdfaid: XMP properties) or PDF/X (GTS_PDFXVersion and GTS_PDFXConformance, in the document information and as pdfxid: or pdfx: XMP properties), e.g. after edits it no longer meets. Output intents and other metadata stay. Fails when the document declares nothing of the kind. Undoable.")
            .with(schema(json!({ "doc": doc(), "standard": { "type": "string", "enum": ["pdfa", "pdfx"] } }), &["doc", "standard"])),
        t("action_list", "List actions", "Action Wizard: the built-in actions (name, description, steps) and every step an action can use (id, label, whether it takes a text argument).")
            .ro()
            .cmd("actions.wizard")
            .with(schema(json!({}), &[])),
        t("action_run", "Run an action", "Action Wizard: run a built-in action (action: its name) or a list of steps ([{step, arg}], ids from action_list) on each PDF in paths, writing the results into folder under the same names. Returns each file's step log or error.")
            .cmd("actions.wizard")
            .with(schema(
                json!({
                    "action": { "type": "string" },
                    "steps": { "type": "array", "items": { "type": "object", "properties": { "step": { "type": "string" }, "arg": { "type": "string" } }, "required": ["step"] } },
                    "paths": { "type": "array", "items": { "type": "string" }, "minItems": 1 },
                    "folder": { "type": "string" },
                }),
                &["paths", "folder"],
            )),
        t("doc_compare_overlay", "Overlay two revisions", "Draw page other_page of the older document (other) over page page of the newer (doc) as a PNG: the old in old_colour (default red), the new in new_colour (default teal), so what both draw is black and what changed keeps a colour. For drawings, whose text order says little. Pages line up by their top-left corners. The image is the new page and as much around it as the old page reaches, so what only the old page draws past the new one's edges shows too. A JSON part gives the pages drawn, where the new page's top-left corner is in the image (new_page_at, in pixels) and any warnings, such as content the renderer left out, which would read as a change.")
            .ro()
            .with(schema(json!({ "doc": doc(), "other": { "type": "integer", "description": "The older document (from doc_open)." },
                "page": { "type": "integer", "minimum": 1, "description": "Page of the newer document (default 1)." },
                "other_page": { "type": "integer", "minimum": 1, "description": "Page of the older document (default: page)." },
                "dpi": { "type": "number", "minimum": 18, "maximum": 300, "description": "Default 96. A page of more than about 33 million pixels, or more than 16384 on a side, at this dpi is refused (an A0 sheet above about 145 dpi)." },
                "old_colour": { "type": "array", "items": { "type": "integer", "minimum": 0, "maximum": 255 }, "minItems": 3, "maxItems": 3 },
                "new_colour": { "type": "array", "items": { "type": "integer", "minimum": 0, "maximum": 255 }, "minItems": 3, "maxItems": 3 },
                "solid_lines": { "type": "boolean", "description": "Count any visible line as full ink, so a detail drawn grey in one revision and black in the other shows black (default true); false compares shades." } }), &["doc", "other"])),
        t("doc_compare", "Compare files", "Compare the text of two open documents: other is the older version, doc the newer. Returns counts and each change (replaced, inserted, deleted) with the old and new text, pages (1-based) and rectangles (points, origin bottom-left).")
            .ro()
            .cmd("doc.compare")
            .with(schema(json!({ "doc": doc(), "other": { "type": "integer", "description": "The older document (from doc_open)." }, "pages": pages("to compare (default: all)"), "limit": { "type": "integer", "minimum": 1, "description": "List at most this many changes (default 500)." }, "visual": { "type": "boolean", "description": "Also compare how pages look (page n with page n, for the pages both documents have; a page only one has gets no entry): regions that differ visually, and each page's similarity (SSIM on brightness, to 4 decimals: 1 for the same look, lower the more they differ; null when a page could not be compared). A change of colour alone that keeps the brightness, or a difference too small to show at 4 decimals, still scores 1, so 1 does not prove the pages look the same." } }), &["doc", "other"])),
        t("doc_compare_report", "Compare report", "Write the compare summary report (a PDF listing every change) to path.")
            .cmd("doc.compare")
            .with(schema(json!({ "doc": doc(), "other": { "type": "integer" }, "path": { "type": "string" }, "pages": pages("to compare (default: all)") }), &["doc", "other", "path"])),
        t("doc_compare_mark", "Mark differences as comments", "Add the differences from other (older) to doc (newer) as comments in doc: highlights over replaced (blue) and inserted (green) text, notes where text was deleted (red), authored Compare. Undoable, one undo step per page marked.")
            .cmd("doc.compare")
            .with(schema(json!({ "doc": doc(), "other": { "type": "integer" }, "pages": pages("to compare (default: all)") }), &["doc", "other"])),
        t("form_detect_fields", "Detect form fields", "Prepare a form ▸ automatic field detection: find the blanks a printed form asks to be filled (underscore runs, lines, empty boxes, rows of comb boxes, small squares for check boxes; on scanned pages read from the pixels) and name each field from its label. With add (default true) the fields are created as one undoable step; otherwise they are only proposed. Returns page (1-based), kind, name and rect (points, origin bottom-left); a row of comb boxes is one text field with comb set to its number of cells, created with the comb flag and that character limit.")
            .cmd("form.detect")
            .with(schema(json!({ "doc": doc(), "pages": pages("to look at (default: all)"), "add": { "type": "boolean" } }), &["doc"])),
        t("form_actions", "Field actions", "Field Properties ▸ Actions: the field's action for each trigger (mouse_up, mouse_down, mouse_enter, mouse_exit, on_focus, on_blur).")
            .ro()
            .cmd("form.prepare")
            .with(schema(json!({ "doc": doc(), "field": { "type": "string" } }), &["doc", "field"])),
        t("form_set_actions", "Set field actions", "Field Properties ▸ Actions: replace the field's actions. Each item: trigger (mouse_up, mouse_down, mouse_enter, mouse_exit, on_focus, on_blur) and one of javascript (source), url, reset (field names; [] for all), menu (Print, NextPage, PrevPage, FirstPage, LastPage), page (1-based), show / hide (field names), submit (URL). Triggers not listed lose their action. Undoable.")
            .cmd("form.prepare")
            .with(schema(
                json!({ "doc": doc(), "field": { "type": "string" }, "actions": { "type": "array", "items": { "type": "object", "properties": {
                    "trigger": { "type": "string", "enum": ["mouse_up", "mouse_down", "mouse_enter", "mouse_exit", "on_focus", "on_blur"] },
                    "javascript": { "type": "string" }, "url": { "type": "string" }, "reset": { "type": "array", "items": { "type": "string" } },
                    "menu": { "type": "string" }, "page": { "type": "integer", "minimum": 1 }, "show": { "type": "array", "items": { "type": "string" } },
                    "hide": { "type": "array", "items": { "type": "string" } }, "submit": { "type": "string" } }, "required": ["trigger"] } } }),
                &["doc", "field", "actions"],
            )),
        t("js_enabled", "JavaScript on or off", "Preferences ▸ JavaScript ▸ Enable Acrobat JavaScript: set it with `enabled`, or read it. With JavaScript off, field scripts other than Acrobat's AF calls don't run.")
            .with(schema(json!({ "enabled": { "type": "boolean" } }), &[])),
        t("ocr_recognize", "Recognize text (OCR)", "Scan & OCR ▸ Recognize text: render pages, read the words in them and add them as invisible text over the page image, so scanned pages become searchable and selectable (a searchable image; the image is not changed). Pages that already have text are skipped unless skip_text_pages or force_ocr say otherwise; words overlapping existing text are omitted and counted as already_on_page. With output_mode \"editable\" nothing is applied: a NEW document of visible text at the recognised boxes is written to out (which must not be the source; empty pages stay blank). engine and strategy choose the readers (an engine that cannot run is an error named up front); the four preprocessing flags clean the raster first. region reads just that part of one page ([x0, y0, x1, y1] in points from the top-left of the displayed page). Returns each page's recognised text, word count or why it was skipped. Needs the engines (ocr_status). Searchable output is undoable as one step.")
            .cmd("ocr.recognize")
            .with(schema(
                json!({
                    "doc": doc(),
                    "pages": pages("to recognise (default: all)"),
                    "dpi": { "type": "number", "minimum": 72, "maximum": 600, "description": "Resolution pages are read at (default 300; a scanned page is read at most at its own resolution)." },
                    "language": ocr_language(),
                    "engine": ocr_engine(),
                    "model": ocr_model(),
                    "strategy": { "type": "string", "enum": ["primary", "confidence", "rover"], "description": "How two engines' readings combine: primary = the first engine alone; confidence = the second engine joins when the first reading's mean confidence is under 70 or unknown; rover = both always read, merged. Default: confidence with engine auto, primary otherwise." },
                    "output_mode": { "type": "string", "enum": ["searchable", "editable"], "description": "searchable (default): invisible text over the pages of the open document. editable: a NEW <document>_ocr-style file of visible text written to out; the source is not touched." },
                    "out": { "type": "string", "description": "Where the editable output is written (required with output_mode editable; a new file: never the source path, never an existing file)." },
                    "region": { "type": "array", "items": { "type": "number" }, "minItems": 4, "maxItems": 4, "description": "[x0, y0, x1, y1] in points from the top-left of the displayed page: read only that part. Needs exactly one page." },
                    "skip_text_pages": { "type": "boolean", "description": "Leave pages that already contain text alone (default true)." },
                    "skip_text_files": { "type": "boolean", "description": "Batch: leave whole files that already contain text alone (they come back skipped, not read)." },
                    "force_ocr": { "type": "boolean", "description": "Read pages and files even when the skip options would leave them alone (default false)." },
                    "auto_rotate": { "type": "boolean", "description": "Turn pages scanned sideways or upside down upright before reading (default false)." },
                    "deskew": { "type": "boolean", "description": "Straighten skewed text lines before reading (default false)." },
                    "denoise": { "type": "boolean", "description": "A 3×3 median filter against scan speckle (default false)." },
                    "binarize": { "type": "boolean", "description": "Sauvola binarization: ink to black, paper to white (default false)." },
                }),
                &["doc"],
            )),
        t("ocr_words", "Words of a recognition (for review)", "The words a recognition finds, for inspection without the GUI: per page, each word's text, its box ([x, y, w, h] in points from the top-left of the displayed page), its confidence and band (high >= 90, medium 70–89, low < 70), which engine read it, and whether it is a suspect (low band). suspects counts the words a reviewer should look at first. Changes nothing on the document. retain_review returns a session-local handle for ocr_review_apply (one per document, at most eight; a new retained recognition replaces the old one). Needs the engines (ocr_status).")
            .ro()
            .with(schema(
                json!({
                    "doc": doc(),
                    "retain_review": { "type": "boolean" },
                    "region": { "type": "array", "items": { "type": "number" }, "minItems": 4, "maxItems": 4 },
                    "pages": pages("to read (default: all)"),
                    "dpi": { "type": "number", "minimum": 72, "maximum": 600 },
                    "language": ocr_language(),
                    "engine": ocr_engine(),
                    "model": ocr_model(),
                    "strategy": { "type": "string", "enum": ["primary", "confidence", "rover"] },
                    "auto_rotate": { "type": "boolean" },
                    "deskew": { "type": "boolean" },
                    "denoise": { "type": "boolean" },
                    "binarize": { "type": "boolean" },
                    "skip_text_pages": { "type": "boolean", "description": "Leave pages that already contain text alone (default true)." },
                    "force_ocr": { "type": "boolean", "description": "Read pages even when the skip options would leave them alone (default false)." },
                }),
                &["doc"],
            )),
        t("ocr_review_apply", "Apply or discard reviewed OCR words", "Accept corrected recognition from ocr_words retain_review. Corrections use 1-based page/word positions and text only; empty text removes a word, omitted words keep their original text and boxes. The stored document guard refuses stale, foreign or consumed reviews. Searchable output is one undoable step; editable requires out and writes a new document (out must not exist yet; the review is kept when it does). discard releases the review without applying it. Input is capped at 65536 words and 4 MiB, never truncated.")
            .cmd("ocr.correct")
            .with(schema(json!({ "doc": doc(), "review": { "type": "integer", "minimum": 1 }, "discard": { "type": "boolean" }, "output_mode": { "type": "string", "enum": ["searchable", "editable"] }, "out": { "type": "string" },
                "corrections": { "type": "array", "maxItems": 65536, "items": { "type": "object", "additionalProperties": false, "properties": { "page": { "type": "integer", "minimum": 1 }, "word": { "type": "integer", "minimum": 1 }, "text": { "type": "string" } }, "required": ["page", "word", "text"] } } }), &["doc", "review"])),
        t("ocr_dictionary", "Read or update an OCR review dictionary", "Read or add/remove words in an OCR Verify dictionary file (one case-insensitive word per UTF-8 line). Choose its per-language ocr-dictionary-<language>.txt path. Paths honor root; updates are atomic. Refuses invalid words, over 65536 entries or over 4 MiB. No document changes.")
            .destructive()
            .cmd("ocr.correct")
            .with(schema(json!({ "path": { "type": "string" }, "add": { "type": "array", "maxItems": 65536, "items": { "type": "string" } }, "remove": { "type": "array", "maxItems": 65536, "items": { "type": "string" } } }), &["path"])),
        t("ocr_recognize_files", "Recognize text in multiple files", "Scan & OCR ▸ Recognize text ▸ In multiple files: read every page of each PDF in paths and write the searchable result into folder under the same name. skip_text_files leaves whole files that already contain text alone (they are their own skipped bucket, nothing is written); skip_text_pages leaves single text pages alone; force_ocr reads regardless of both. Every output name is checked before the first page is read: two paths sharing a file name (from different folders) are refused, and a file of that name already in folder aborts the batch, with the names in the error. Each written file carries a low_confidence note when words at or under 60 confidence sit on it (1-based sorted pages). Returns, per file, the output path, word count, skipped pages or the error, plus recognized/words/skipped_files totals. Needs the engines (ocr_status).")
            .cmd("ocr.recognize_batch")
            .with(schema(
                json!({
                    "paths": { "type": "array", "items": { "type": "string" }, "minItems": 1 },
                    "folder": { "type": "string" },
                    "dpi": { "type": "number", "minimum": 72, "maximum": 600 },
                    "language": ocr_language(),
                    "engine": ocr_engine(),
                    "model": ocr_model(),
                    "strategy": { "type": "string", "enum": ["primary", "confidence", "rover"] },
                    "skip_text_pages": { "type": "boolean", "description": "Leave pages that already contain text alone (default true)." },
                    "skip_text_files": { "type": "boolean", "description": "Leave whole files that already contain text alone (default false)." },
                    "force_ocr": { "type": "boolean", "description": "Read even where the skip options would leave things alone (default false)." },
                    "auto_rotate": { "type": "boolean" },
                    "deskew": { "type": "boolean" },
                    "denoise": { "type": "boolean" },
                    "binarize": { "type": "boolean" },
                }),
                &["paths", "folder"],
            )),
        t("ocr_status", "OCR status", "Whether text recognition is available, where it looks for models (release packages include them; a source build fetches them with `cargo xtask models`; PDFCRAFT_MODELS overrides), its languages, and the engines: ocrs (built in, models) and tesseract (an installed program, with its path).")
            .ro()
            .cmd("ocr.recognize")
            .with(schema(json!({}), &[])),
        t("ocr_engines", "OCR engines", "List every engine a recognize tool's engine or model may name: ocrs (built in), tesseract (an installed program) and each OCR add-on found in the ocr-addons folder of each model search directory (ocr_models). Returns each engine's name, engine, source (built-in, program or add-on), label, the language codes it reads (an add-on's as its manifest states them; empty when unstated), its folder, and runnable; one that cannot run says why under unavailable (an engine this build lacks, missing model files, no Tesseract program). An add-on runs only when its manifest lists a SHA-256 for both model files; before it is loaded, every file the manifest lists is checked. An add-on named ocrs or tesseract is reached through model, as engine names the built-in one. Add-on folders skipped or shadowed are listed under notes; folders outside the automation read root are counted under outside, not read. Lists only: nothing is installed, downloaded or loaded.")
            .ro()
            .cmd("ocr.recognize")
            .with(schema(json!({}), &[])),
        #[cfg(not(target_arch = "wasm32"))]
        t("ocr_models", "OCR model add-ons", "List the OCR model add-ons found in folder, or in the ocr-addons folder of each model search directory (ocr_status) when folder is omitted. An add-on is a folder holding a pdfcraft-ocr-model.txt manifest (name, engine, label, languages, version, licence, SHA-256 per file); a folder named ocrs directly under a root is a bare ocrs model. Up to 3 folder levels are searched; links are not followed. Returns each model's name, engine, label, languages, version, licence and folder, and whether every listed file matches its SHA-256 (verified; unverified says why: a mismatch names the file and both digests; files over 1 GiB, or past 4 GiB in one call, are not checked). On a repeated name the first found wins; the others are listed under shadowed with shadowed_by. Folders skipped for a bad manifest, a link, unknown manifest keys or a limit are listed under notes. Roots and folders outside the automation read root are counted under outside, not read. verify false skips the hashing. Lists only: nothing is installed, downloaded or run; a recognize tool reads with an add-on through its engine or model argument (ocr_engines).")
            .ro()
            .cmd("ocr.recognize")
            .with(schema(json!({ "folder": { "type": "string" }, "verify": { "type": "boolean", "description": "Check each listed file's SHA-256 (default true)." } }), &[])),
        t("chess_detect", "Find chess diagrams", "Chess ▸ Scan diagrams: find the chess diagrams on pages, from embedded images, contours on the rendered page, text in chess diagram fonts and boards drawn as filled squares, joined into one diagram each and numbered in reading order (column by column unless order is row): diagram n is the same diagram in every chess tool. Returns, per page, each diagram's rect (points from the top-left of the displayed page), bbox_user (PDF user space), the detector that placed it and every detector that saw it (image, contour, font, vector), score, dpi_hint, corners when the board is turned or skewed, and whether its position is in the text; truncated when the page had more than max_per_page; notes on anything skipped. Read-only; needs no model.")
            .ro()
            .with(schema(chess_props(false), &["doc"])),
        t("chess_diagram_crop", "Render a chess diagram's place on its page", "The page's own picture of a diagram, for an agent to look at (plan A9-I13; the app's Diagram tab shows it as Original): diagram index of page, numbered as chess_detect numbers it (with the same dpi, order, max_per_page and allow_unverified_fonts), rendered alone at image_dpi (150 by default, 36 to 600; lower when a side would pass 4096 pixels, and dpi says what it was) with margin points of the page around it (0 by default, at most 72), as the page is displayed: turned as it turns, with the edits not yet saved. Returns page, index, rect (the diagram's box, points from the top-left of the displayed page), bbox_user (PDF user space), area (the part of the page rendered, the same way as rect), dpi, width, height and bytes, and the PNG beside them; with out, the PNG is written there instead (atomically; confined to --root; not over an open document's file unless overwrite) and written names it. Writing is refused for a document that does not allow copying, and for an encrypted one unless allow_encrypted (the PNG is not encrypted). The document is not changed.")
            .with(schema(
                {
                    let mut props = chess_props(false);
                    if let Some(o) = props.as_object_mut() {
                        o.remove("pages");
                        let extra = json!({
                            "page": { "type": "integer", "minimum": 1, "description": "The diagram's page." },
                            "index": { "type": "integer", "minimum": 1, "description": "The diagram's number on the page, as chess_detect numbered it (with the same dpi, order, max_per_page and allow_unverified_fonts)." },
                            "image_dpi": { "type": "number", "minimum": 36, "maximum": 600, "description": "The picture's resolution (default 150)." },
                            "margin": { "type": "number", "minimum": 0, "maximum": 72, "description": "Points of the page around the diagram's box (default 0)." },
                            "out": { "type": "string", "description": "Write the PNG to this file instead of returning it (relative to --root when set)." },
                            "overwrite": { "type": "boolean", "description": "Let out be the file of an open document (default false: refused)." },
                            "allow_encrypted": { "type": "boolean", "description": "With out, write the picture of an encrypted document, unencrypted (default false: refused)." },
                        });
                        if let Value::Object(extra) = extra {
                            o.extend(extra);
                        }
                    }
                    props
                },
                &["doc", "page", "index"],
            )),
        t("chess_read", "Read chess diagrams","Chess ▸ Scan diagrams ▸ Read: find the diagrams as chess_detect does and read each into a position. A diagram set in a chess font is read exactly from the text, with no model; the others need the user's piece model (chess_status) and otherwise say unreadable: no_model, with the reason. A reading gives fen, legal and legality (with violations), side_to_move and how it was decided (side_source: MoveNumber for the first bold move number under the diagram in a born-digital PDF, Legality when the position proves it, Default for White assumed), orientation, min_confidence (the weakest square, not the mean), accepted (legal and every square at least 0.80; a reading the decoder repaired never is, and goes to review), uncertain squares with their second reading, repairs, the dpi it was read at, and lichess_url only for a legal position the decoder did not repair. Read-only.")
            .ro()
            .with(schema(chess_props(true), &["doc"])),
        t("chess_diagram_states", "Count chess diagrams by state", "Chess ▸ Diagrams ▸ the counts the panel's chips show (plan A8): find and read the diagrams as chess_read does, put the corrections kept for doc in store in place unless corrections is false, and count each diagram by its state, by the rule the Chess diagrams panel uses: corrected or verified (a correction kept for it, which outranks the reading), reference (with reference_pgn: read, with confidence or a doubt, and the book's PGN has its pieces, and its side to move unless that was assumed), read (the reading passed the gate), review (read, with a doubt or a repair), unread (not read, or no piece model) and error (the reading failed). Returns diagrams, to_review (review, unread and error: the panel's review queue), states (a count for each of read, review, reference, verified, corrected, unread, error), pages (each page with a diagram: page, diagrams, states), generation, corrections (the file read and how many it keeps) and reference (pgn, games, moves; null without reference_pgn). Nothing is written to the corrections: the PGN only counts. Read-only.")
            .ro()
            .with(schema(
                {
                    let mut props = chess_props(true);
                    insert_corrections(&mut props);
                    if let Some(o) = props.as_object_mut() {
                        o.insert("reference_pgn".into(), json!({ "type": "string", "description": "The book's own PGN, at most 32 MiB (relative to --root when set; without it, the one kept for doc, see reference): a diagram read whose position it has counts as reference." }));
                        insert_kept_reference(o);
                    }
                    props
                },
                &["doc"],
            )),
        t("chess_read_area", "Read chess text in an area", "Chess ▸ PGN toolbar ▸ OCR area: read the rectangle rect (PDF user space, either corner first) of page with chess OCR, as the capture tool does on a scan: only that area rendered (300 dpi, less for an area over 4096 px a side), the user's chess-glyphs model (chess_status; without it the call fails and says where to put it), the general OCR for the prose when general_ocr (true by default) and its models are installed, the piece letters read in lang (en by default), then the legality repair. Returns text, lines, edits and flags (words the repair changed or doubted), moves (number, text as printed, san in English, rect from the top-left of the displayed page), and alternatives: every glyph's rect, text, margin (1 − p2/p1 of its top two readings: 0 a tie, 1 certain; the app underlines a glyph below 0.5) and its top three choices with their probabilities. With fen or pgn it also plans capturing the text after at (an address as in chess_pgn_edit; the main line's last move by default) in mode (as chess_pgn_edit's capture op), and capture gives the plan as chess_pgn_edit does, with stopped: each move of the chosen place that did not play, the position it was to be played in, and the legal moves near it (near in English SAN, near_as_printed in lang), which are offered and never applied. Refused for a degenerate area (not finite, under 4 pt a side on the page) and when the document's permissions don't allow copying. Read-only: nothing is applied and the document is not changed.")
            .ro()
            .with(schema(
                json!({
                    "doc": doc(),
                    "page": { "type": "integer", "minimum": 1, "description": "The page, 1-based." },
                    "rect": { "type": "array", "items": { "type": "number" }, "minItems": 4, "maxItems": 4, "description": "The area, [x0, y0, x1, y1] in PDF user space (points, y up)." },
                    "lang": { "type": "string", "maxLength": 8, "description": "The language of the piece letters: en (default), pt, de, es, fr, it, ru, nl, pl, cs, hu, da, sv, no, fi, ro, is or ca." },
                    "general_ocr": { "type": "boolean", "description": "Read the prose with the general OCR when its models are installed (default true)." },
                    "models_dir": { "type": "string", "description": "A file path to the folder holding chess-glyphs.onnx/.json (relative to --root when set). Default: PDFCRAFT_MODELS, then beside the executable." },
                    "fen": { "type": "string", "maxLength": 256, "description": "Plan a capture into a game from this position. Not with pgn." },
                    "pgn": { "type": "string", "maxLength": 1048576, "description": "Plan a capture into this game (its first). Not with fen." },
                    "at": { "type": "string", "maxLength": 65536, "description": "The move the text goes after: main:<half-move> or path:<i.j.k>, as in chess_pgn_edit (default: the main line's last move)." },
                    "mode": { "type": "string", "enum": ["auto", "line", "variation", "subvariation", "comment", "comment_before"], "description": "How the text goes in (default auto)." },
                }),
                &["doc", "page", "rect"],
            )),
        t("chess_document", "Recognised chess document", "Chess ▸ Recognised document: read pages into one document of headings, paragraphs of chess text and diagrams in reading order, with the games replayed from the diagram before them (or from the initial position at 1.) into variation trees. Diagrams are found and read as chess_read does (scan settings and models_dir alike). Text comes from the text layer; the piece letters' language is chosen from all the pages unless lang names it. Headings are blocks set larger than the body text. Moves are valid, illegal, ambiguous, out of sequence (flagged and stopping their line, never dropped), not reached, unchecked (before any position) or a caption (the move a \"Position after:\" caption under a diagram names: not played again, it gives the diagram its side to move and number). Returns a summary (pages, lang, headings, paragraphs, diagrams, games, moves and how many are valid, flagged or captions, pages whose text layer needs OCR, notes, the corrections used); a diagram corrected in the corrections folder (chess_correction_set) takes the position a person set, read_by user, unless corrections is false; include adds the document as JSON (document) and the games as PGN (pgn) to the reply, and out / pgn_out write them to files. out, pgn_out and cipher_out each need a file of their own, and none may be the file of an open document or a file the call reads (reference_pgn, cipher_in) unless overwrite is true. The document is not changed.")
            .with(schema(
                {
                    let mut props = chess_props(true);
                    if let Some(o) = props.as_object_mut() {
                        o.insert("lang".into(), json!({ "type": "string", "maxLength": 16, "description": "The piece letters' language as a BCP 47 tag (en, de, fr, es, pt, it, nl, ru, …). Default: chosen from the pages." }));
                        o.insert("ocr".into(), json!({ "type": "string", "enum": ["auto", "off", "all"], "description": "Chess OCR of the page image instead of the text layer: auto (default) on pages whose layer is poor or missing, or is another program's invisible OCR over a scan; off (a born-digital book: never, poor pages are listed in needs_ocr); or all pages (a scanned book). Needs the user's chess-glyphs model; the general OCR reads prose when its models are installed. ocr_pages says what it read." }));
                        o.insert("cipher_in".into(), json!({ "type": "string", "description": "A book cipher saved by an earlier run (cipher_out), to start chess OCR from: what the book's figurine fonts or misreadings map to, learned on other pages." }));
                        o.insert("cipher_out".into(), json!({ "type": "string", "description": "Save the book cipher these pages taught (JSON), for later runs on the same book." }));
                        o.insert("include".into(), json!({ "type": "array", "items": { "type": "string", "enum": ["json", "pgn"] }, "description": "Add the document (json) and/or the games as PGN (pgn) to the reply." }));
                        o.insert("out".into(), json!({ "type": "string", "description": "Write the document as JSON to this file." }));
                        o.insert("pgn_out".into(), json!({ "type": "string", "description": "Write the games as PGN to this file." }));
                        o.insert("overwrite".into(), json!({ "type": "boolean", "description": "Write an output even when it is the file of an open document or a file this call reads (default false: refused, so a book or its PGN is never replaced unasked). Two outputs of one call never share a file." }));
                        o.insert("reference_pgn".into(), json!({ "type": "string", "description": "The book's own PGN (a course's or an e-book's games), at most 32 MiB and 4,096 games (without it, the one kept for doc, see reference): each move of the text is linked to it as confirmed, recovered (the reader could not play it, the PGN did: its status is kept and it gets a from_reference review flag with the PGN's move), conflict (played to a position the PGN does not have) or absent, and each move of the document JSON gets reference {kind, game, node}, its game counting from 0. The reply's reference field sums it up: games, moves, stopped_games, linked counts, cut (null, or games, moves or memory: the cap past which the index left the rest of the PGN out, at most 4,096 games, a million moves and 22 MiB of index, about 250,000 moves; plan A9-I3b), diagrams placed on a PGN move, the game each page discusses (pages and games from 1) and warnings, one of them when under 30% of the moves on the first 20 pages read are in the PGN and one when it was cut. The PGN is indexed once a session for the same text. Diagrams (R3): one whose pieces are those of the PGN move it was aligned with is confirmed, and shows that move's position, side to move, castling and move number (reference.fen; its reading stays what was printed); when one shows another position than its reading (or its reading only assumed the side), the moves after it are walked again from it and aligned once more, and reference.walked_again is true (plan A9-L8); one 1 or 2 squares from a position linked on its page or the pages beside it gets a suggestion, its reading left alone (reference {kind: suggested, fen, changes: [{square, from, to}]}); a position a person set is never changed, and nothing is written to the corrections. reference.diagrams counts linked, confirmed and suggested. The text is not changed." }));
                        insert_kept_reference(o);
                    }
                    insert_cache(&mut props);
                    insert_cipher_store(&mut props);
                    insert_corrections(&mut props);
                    props
                },
                &["doc"],
            )),
        t("chess_errata", "Chess notation errata", "Chess ▸ notation errata (plan A9-N19): read pages as chess_document does (the book's PGN, corrections and scan settings alike) and list what the book printed that its own moves do not bear out, one row per issue: capture_mark (a capture mark on a move that takes nothing: Nxd8 to an empty square), check_mark and mate_mark (a + or # on a move that gives no check or does not mate; a mark left out is no erratum, many books print none), move_number (a numbered move that neither continues its line nor points back into it), and book_pgn (with the book's PGN, given as reference_pgn or kept for doc: a move the reader played to a position the PGN does not have, which the PGN plays from another position, on a born-digital page only, read from its good text layer with no word of the move repaired; a conflict the user settled in the app by keeping the book's move is left out and counted in reference.kept_as_printed, and conflicts on pages read by OCR or with a repaired word in reference.not_judged). Each row has a kind (plan A9-N19b): misprint for the marks, where the printed x, + or # disagrees with the position the move was played in, and check for move_number and book_pgn and for a mark on a page read by OCR (it may be a misread character), which may be where the reading strayed (a line label not attached, a move cited in prose) rather than the book; misprints come first, each kind in reading order, and kind (misprint, check, engine or all, the default) lists one kind only. With evals_store (plan A9-N17a), a ! or !! the engine refutes by the evaluations kept there (chess_engine_review's finding refuted, by limits) is a row too: issue refuted_sign, kind engine, expected the engine's move instead, detail what it found; they come last, in reading order, and the reply's evals says what the store held. As CSV (format csv, the default; RFC 4180 with a header, a field a spreadsheet would run as a formula begun with ') or a Markdown table (format markdown), with the columns page (the PDF's page, from 1), page_label (as the book numbers it: its /PageLabels, else the numbers it prints), move (the move's number in its game, 4...), printed (as printed, with its printed number), issue, expected (the move as played, the number expected, or the PGN's move), detail (in English; for book_pgn the PGN's game and the squares where the two positions differ), read_from (text or ocr: on a page read by OCR a mark may be a misread character) and kind (misprint or check; the Markdown says to check). Written to out (confined to --root; bom puts a UTF-8 byte order mark first for Excel), else returned as text. Returns rows, kind (the filter), kinds (a count per kind of all the rows found, before the filter), issues (a count per issue of the rows listed), pages, born_digital_pages, ocr_pages, needs_ocr, notes, corrections, reference (as chess_document's, with kept_as_printed and not_judged) and reference_kept. The document is not changed.")
            .with(schema(
                {
                    let mut props = chess_props(true);
                    if let Some(o) = props.as_object_mut() {
                        o.insert("format".into(), json!({ "type": "string", "enum": ["csv", "markdown"], "description": "csv (default) or markdown (a table under a title)." }));
                        o.insert("kind".into(), json!({ "type": "string", "enum": ["all", "misprint", "check", "engine"], "description": "Which rows: all (default), misprint (a printed mark the position does not bear out: the book's), check (a number out of sequence, a mark on a page read by OCR or a conflict with the book's PGN: may be the reading's) or engine (with evals_store: a ! the engine refutes)." }));
                        o.insert("evals_store".into(), json!({ "type": "string", "description": "The folder of the evaluations the app's engine kept (as chess_engine_review's, relative to --root when set): with it, a ! or !! the engine refutes is a row too, refuted_sign of kind engine (plan A9-N17a), judged by limits." }));
                        o.insert("limits".into(), json!({ "type": "object", "description": "With evals_store: what a ! is held to, as chess_engine_review's limits (refuted, questioned, bands, min_depth; decision D29's by default)." }));
                        o.insert("out".into(), json!({ "type": "string", "description": "Write the list to this file (default: returned as text)." }));
                        o.insert("overwrite".into(), json!({ "type": "boolean", "description": "Write out even when it is the file of an open document or a file this call reads (default false: refused)." }));
                        o.insert("bom".into(), json!({ "type": "boolean", "description": "CSV to out: start the file with a UTF-8 byte order mark, which Excel needs to read figurines and accents (default false)." }));
                        o.insert("title".into(), json!({ "type": "string", "maxLength": 200, "description": "Markdown: the title (default: the document's name)." }));
                        o.insert("lang".into(), json!({ "type": "string", "maxLength": 16, "description": "The piece letters' language as a BCP 47 tag (en, de, fr, es, pt, it, nl, ru, …). Default: chosen from the pages." }));
                        o.insert("ocr".into(), json!({ "type": "string", "enum": ["auto", "off", "all"], "description": "Chess OCR of the page image instead of the text layer, as chess_document: auto (default), off (a born-digital book) or all (a scanned book)." }));
                        o.insert("cipher_in".into(), json!({ "type": "string", "description": "A book cipher saved by an earlier run (cipher_out of chess_document), to start chess OCR from." }));
                        o.insert("reference_pgn".into(), json!({ "type": "string", "description": "The book's own PGN, at most 32 MiB and 4,096 games (relative to --root when set; without it, the one kept for doc, see reference): its moves decide the book_pgn rows." }));
                        insert_kept_reference(o);
                    }
                    insert_cache(&mut props);
                    insert_corrections(&mut props);
                    props
                },
                &["doc"],
            )),
        t("chess_conflicts", "Conflicts with the book's PGN", "Chess ▸ List conflicts with the book's PGN, without the interface: read pages (default all) as chess_document does (the corrections and scan settings alike), link them to the book's PGN (reference_pgn, or the one kept for doc; refused when there is none) and list every move the reader played to a position the PGN does not have and the PGN plays from another one, in reading order, on every page (chess_errata lists only those of born-digital pages with no word repaired, as possible mistakes of the book). show narrows them: all (default), review (no choice made yet) or decided. By default the reply has conflicts, a row each: page (from 1), page_label (as the book numbers it), block and inline (its place, as chess_reference_decide takes it), move (its number in its game), printed, pgn_move (the PGN's, with its number), game (the PGN's game), detail (in English, with the squares where the two positions differ), read_from (text or ocr) and choice (book, pgn or null). With format csv (RFC 4180, a field a spreadsheet would run as a formula begun with ') or markdown (a table) they are returned as text instead, or written to out (confined to --root; csv unless format says markdown; bom puts a UTF-8 byte order mark first for Excel). Also returns rows, review and decided (how many of each before show), pages, needs_ocr, notes, corrections, reference and reference_kept. The document is not changed.")
            .with(schema(
                {
                    let mut props = chess_props(true);
                    if let Some(o) = props.as_object_mut() {
                        o.insert("format".into(), json!({ "type": "string", "enum": ["rows", "csv", "markdown"], "description": "rows (default: in the reply), csv or markdown (a table under a title)." }));
                        o.insert("show".into(), json!({ "type": "string", "enum": ["all", "review", "decided"], "description": "Which conflicts: all (default), review (no choice made) or decided." }));
                        o.insert("out".into(), json!({ "type": "string", "description": "Write the list to this file (default: returned)." }));
                        o.insert("overwrite".into(), json!({ "type": "boolean", "description": "Write out even when it is the file of an open document or a file this call reads (default false: refused)." }));
                        o.insert("bom".into(), json!({ "type": "boolean", "description": "CSV to out: start the file with a UTF-8 byte order mark, which Excel needs to read figurines and accents (default false)." }));
                        o.insert("title".into(), json!({ "type": "string", "maxLength": 200, "description": "Markdown: the title (default: the document's name)." }));
                        o.insert("reference_pgn".into(), json!({ "type": "string", "description": "The book's own PGN, at most 32 MiB and 4,096 games (relative to --root when set; without it, the one kept for doc, see reference)." }));
                        insert_kept_reference(o);
                        insert_text_reading(o);
                    }
                    insert_cache(&mut props);
                    insert_corrections(&mut props);
                    props
                },
                &["doc"],
            )),
        t("chess_bookmarks", "Make a chess book's bookmarks", "Chess ▸ the book's bookmarks (plan A9-N6): read pages (default all) as chess_document does (the corrections and scan settings alike) and make the book's outline under one new first bookmark, title (default Chess), in one undoable step (Add chess bookmarks). Made again, the tree takes the place of the one this tool or the app made before, found by its own mark (/PCMark /ChessBook) wherever it was moved and whatever it was named, with any change made inside it; replace false keeps it and adds another. Every other bookmark stays, and so does a tree an edition up to 1.3.1 made, which has no mark. The outline: its chapters (its headings, level 1 or 2 as read; running heads, folios and text inside diagrams left out), its games (those whose header names both players, numbered in the book's order and titled as an index prints them: 3. Fischer–Spassky, Siegen 1970) and its exercises (the diagrams a caption numbers: exercise_label and the number, Exercise 185), in reading order, the games and exercises one level under the heading before them. include narrows the kinds. dry_run shows the outline and changes nothing (the preview). index gives the index of the book's games (those with a header) as csv (RFC 4180: number, white, black, event, site, date, round, result, eco, page, page_label; a cell a spreadsheet would run as a formula begun with ') or markdown (a table), returned as index, or written to out (confined to --root; bom puts a UTF-8 byte order mark first for Excel). Returns title, dry_run, replaces (how many trees made before go, or would go in a dry run), applied (and why not: nothing to bookmark), document (as other edits do), entries, chapters, games, exercises, tree (level, kind, title, page from 1, page_label: as the book numbers it), pages, needs_ocr, notes, corrections, and index_games with index or out. Refused when the document does not allow assembling (bookmarks are an assembly change).")
            .with(schema(
                {
                    let mut props = chess_props(true);
                    if let Some(o) = props.as_object_mut() {
                        o.insert("dry_run".into(), json!({ "type": "boolean", "description": "Show the outline without making it (default false)." }));
                        o.insert("include".into(), json!({ "type": "array", "items": { "type": "string", "enum": ["chapters", "games", "exercises"] }, "maxItems": 3, "description": "The kinds of bookmarks to make (default all three)." }));
                        o.insert("title".into(), json!({ "type": "string", "maxLength": 120, "description": "The book's own bookmark, which holds the others (default Chess)." }));
                        o.insert("replace".into(), json!({ "type": "boolean", "description": "Replace the bookmarks this tool or the app made before (default true); false adds another tree." }));
                        o.insert("exercise_label".into(), json!({ "type": "string", "maxLength": 60, "description": "What an exercise's bookmark says before its number (default Exercise)." }));
                        o.insert("index".into(), json!({ "type": "string", "enum": ["csv", "markdown"], "description": "Also give the index of the book's games, as CSV or a Markdown table." }));
                        o.insert("out".into(), json!({ "type": "string", "description": "Write the index to this file (needs index; default: returned as index)." }));
                        o.insert("overwrite".into(), json!({ "type": "boolean", "description": "Write out even when it is the file of an open document or a file this call reads (default false: refused)." }));
                        o.insert("bom".into(), json!({ "type": "boolean", "description": "CSV to out: start the file with a UTF-8 byte order mark (default false)." }));
                        o.insert("lang".into(), json!({ "type": "string", "maxLength": 16, "description": "The piece letters' language as a BCP 47 tag (en, de, fr, es, pt, it, nl, ru, …). Default: chosen from the pages." }));
                        o.insert("ocr".into(), json!({ "type": "string", "enum": ["auto", "off", "all"], "description": "Chess OCR of the page image instead of the text layer, as chess_document: auto (default), off (a born-digital book) or all (a scanned book)." }));
                        o.insert("cipher_in".into(), json!({ "type": "string", "description": "A book cipher saved by an earlier run (cipher_out of chess_document), to start chess OCR from." }));
                    }
                    insert_corrections(&mut props);
                    props
                },
                &["doc"],
            )),
        t("chess_add_lichess_links", "Add lichess links", "Chess ▸ Add lichess links: under each diagram whose position is known, a small blue label (Helvetica, default \"Analyze on lichess\", 8 pt) with a link to the position's lichess.org analysis board. Diagrams are found and read as chess_read does. A diagram corrected in the corrections folder (chess_correction_set) is linked to the position a person set, unless corrections is false. Only a legal position the decoder did not repair is linked, and by default only a reading that passed the gate (allow_unaccepted also takes legal readings with an uncertain square); a page that already links to the same position is skipped. The link opens the board from the side the diagram is printed from (?color=black for one printed from Black's side). A label and its link are marked as this tool's (the link /PCMark /Added, both the same /PCKey naming the diagram and the address) and found again by that mark, never by where they are: run again after a correction, a diagram's own pair is replaced in the same step, never stacked, wherever its label was moved (replaces: the address taken away); a stale pair beside its current one goes (removed). Only a pair of this tool's is ever taken away, and only by its own diagram's run: a pair whose label text or link address someone changed stays and the diagram is skipped, and so does any other lichess link by the diagram (the book's own, or one drawn over the label). A pair from an older build, which marked neither, counts only in the shape it wrote (a lichess link exactly over a label saying the label's text) by one diagram alone. A confirmed position whose diagram's reading does not say which side it is printed from is linked from White's, and the link's note says so. The label goes below the diagram, else to its right, else above it, clear of the page edge, of other diagrams and labels and of the page's links and added items. Returns the links added (page, index, fen, url, side, rect from the top-left of the displayed page, link_user, replaces, note), the stale pairs removed (page, index, url) and the diagrams skipped with the reason. One undo step; the label is added text that can be moved or edited later. dry_run changes nothing. Nothing is fetched: the link opens when a reader clicks it. Needs permission to change the document.")
            .with(schema(
                {
                    let mut props = chess_props(true);
                    if let Some(o) = props.as_object_mut() {
                        o.insert("label".into(), json!({ "type": "string", "maxLength": 80, "description": "The label's text, one line Helvetica can draw (WinAnsi). Default \"Analyze on lichess\"." }));
                        o.insert("size".into(), json!({ "type": "number", "minimum": 4, "maximum": 48, "description": "The label's size in points (default 8)." }));
                        o.insert("allow_unaccepted".into(), json!({ "type": "boolean", "description": "Also link legal readings that did not pass the reading gate (default false). Repaired readings are never linked." }));
                        o.insert("dry_run".into(), json!({ "type": "boolean", "description": "Only say what would be done; change nothing (default false)." }));
                    }
                    insert_corrections(&mut props);
                    props
                },
                &["doc"],
            )),
        t("chess_export_html", "Export chess document as HTML", "Chess ▸ Export ▸ HTML: read pages as chess_document does and write one static HTML file to out (no script, nothing fetched): headings, paragraphs with moves (figurines: unicode ♞f3 by default, letters in letters_lang, or as printed), annotation glyphs, and each diagram redrawn as an inline SVG board (diagrams: svg) or its FEN (fen), with a link to the position on lichess under it (links, default true; link_text). Pieces come from PDFCRAFT_CHESS_PIECES, a pieces folder beside the executable or an installed Chess Merida, else plain geometric ones (pieces: geometric forces them). Figurines and annotation signs use the fonts named by PDFCRAFT_CHESS_TEXT_FONT or found in the fonts folder beside the executable: a figurine font by letters (SemFig) or with Unicode chess symbols, and ISChess for the signs (text_font and sign_font: path, family, role, format, used, error). Readable back: each diagram is a figure with data-fen, each move a span with data-san (and data-fen after it), a diagram that was not read is a figure with class unread; anything to review has class review. Returns out, bytes, pages, lang, diagrams (drawn, unread), games, the piece set used, pages needing OCR, notes and the corrections used: a diagram corrected in the corrections folder (chess_correction_set) is drawn, linked and played from the position a person set, unless corrections is false. out, cipher_out and Markdown's image folder each need a file of their own, and none may be the file of an open document or a file the call reads (reference_pgn, cipher_in) unless overwrite is true; with files confined, paths in the reply are relative to the root, or a file name with outside_root. The document is not changed.")
            .with(chess_export_schema()),
        t("chess_export_epub", "Export chess document as EPUB", "Chess ▸ Export ▸ EPUB: the chess_export_html document as an EPUB 3 book at out: one XHTML page per PDF page (the same markup and inline SVG boards), a table of contents from the headings (or the pages), the package document with a stable identifier made from the PDF's bytes and the date, and a cover image drawn from the first page (at most 1600 px on its long side; when it cannot be drawn the book has none and the reply's notes say so). No script, nothing fetched. The user's figurine and sign fonts go in the package when found (one whose licence forbids embedding, OS/2 fsType Restricted or bitmaps only, or a WOFF or WOFF2 file, whose licence cannot be checked, is refused and text_font says why); the package says how it can be read (schema:accessMode, accessibilityFeature, accessibilityHazard, accessibilitySummary), dc:creator (the PDF's author) and dc:source (its file name); every page starts with a page break named by its printed number, listed in the navigation's page list; the pages share one styles.css; the identifier comes from the PDF's /ID when it has one. Same options and reply as chess_export_html. The document is not changed.")
            .with(chess_export_schema()),
        t("chess_export_docx", "Export chess document as Word", "Chess ▸ Export ▸ Word: the chess_export_html document as a .docx file at out: a flowing document in the book's language (w:lang): Word headings, paragraphs whose moves and annotation glyphs spelling checks skip (w:noProof), piece letters and signs in the user's figurine font (SemFig) and sign font (ISChess) when found, as chess_export_html sets them (named, not embedded: the reply's notes say they must be installed where the file is read), and each diagram as a picture 3 inches a side (the same board as the PDF replacement) in SVG, which Word 2016 and later draw and print at any size (no <use>: each piece in place), with a paletted PNG of diagram_px pixels (default 432, at most 64 colours) for readers that cannot; a position printed again is one picture in the file, stored once; bytes says the file's size whose text alternative (wp:docPr descr) says the position in words, with a caption in Word's Caption style kept on its page: the PGN's comment for it (Page 17 · diagram 1 of 2), its FEN and, with links, its lichess address as a real hyperlink (only http/https addresses become links). A diagram that was not read is said in words. Same options and reply as chess_export_html (diagrams does not apply). The document is not changed.")
            .with(chess_export_schema()),
        t("chess_export_rtf", "Export chess document as RTF", "Chess ▸ Export ▸ RTF: as chess_export_docx, written as an .rtf file at out (figurines as \\uN? escapes, moves \\noproof, diagrams as PNG pictures whose wzDescription is their text alternative); its font table lists every font a run names.")
            .with(chess_export_schema()),
        t("chess_export_markdown", "Export chess document as Markdown", "Chess ▸ Export ▸ Markdown: the chess_export_html document as a .md file at out: # headings, paragraphs with moves (figurines as chess_export_html; text escaped so it stays text), and each diagram as an image whose alt text says it in the book's language (Diagram 1, page 17: White to move. White: Kg1…; with the printed page number) and whose title is its FEN, ![…](<name>_diagrams/diagram-pNNNN-k.png \"FEN\"), written as PNG into a folder beside the file (its name with what Windows does not allow made _; diagrams: fen sets the FEN in backticks and writes no images), with its lichess link under it. A front matter gives title and lang, and a rule comes before each chapter (each heading of the book's top level), not at each page. Same options and reply as chess_export_html, plus image_dir (the folder, relative to out). The document is not changed.")
            .with(chess_export_schema()),
        t("chess_export_pgn", "Export chess games as PGN", "Chess ▸ Export ▸ PGN: every game found in the text (roster, SetUp/FEN from the diagram it starts at, NAGs, comments, variations), for each legal, unrepaired diagram positions asks for a game with no moves holding its position (unused, the default: those no game starts from or reprints; all; none), and $220 on the move whose position a diagram reprints, all with PdfPage (the physical page, from 1) and PdfDiagram tags, PdfPageLabel when the page's printed number differs, SourceTitle (the export title), and a first comment naming the page and diagram in the book's language (Page xvii · diagram 1 of 2); a position's game has the title as its Event and Round -; in the order of the book, written to out. A position whose reading did not pass review says so in a comment. Reply as chess_export_html, plus position_games (how many such games were added) and positions_skipped (each diagram positions asked a game for that got none: page from 1, diagram from 1, reason not_read, illegal or repaired) and pgn_warnings (what writing left out of a game, never in silence: game from 1, kind moves_left_out, a move no legal move explains with the moves after it, game_left_out, a game whose start is no position, comment_cut, tag_cut or tags_dropped). With the book's PGN (reference) its games come first, with the book's text as comments, then the diagrams' games positions asks for (unused: those linked to no move of it). Every PGN is written the same way: lines of at most 79 characters (a longer word alone on its line), a comment printed after a move's variations right before the next move, figurines in comments as letters. variations, comments and nags leave things out of the moves (all kept by default; the tags are always written), and dialect writes for lichess or ChessBase. A comment's commands ([%clk], [%eval]…) are kept where they were. The document is not changed.")
            .with(chess_export_pgn_schema()),
        t("chess_export_exercises", "Export a chess book's exercises as PGN", "Chess ▸ Export ▸ Exercises (plan A9-N10, decision D20): read pages (default all) as chess_export_pgn does (corrections, scan settings, OCR and the book's PGN alike) and write the book's exercises to out as a standard problem PGN, the one ChessBase's Replay training, lichess studies, Chessable private courses and the Anki add-ons that take PGN read. An exercise is a diagram the book numbers (its caption's number: №185, 1675, Exercise 12) whose solution was read, from the moves after it or from a solution that names its number pages later. Each is a game with SetUp \"1\" and FEN (the position its solution starts from), its solution as the main line with the book's variations and comments, Result as printed (else 1-0 or 0-1 when the main line ends in mate, else *), Event the title when the game has none, Round its number, the origin's tags (PdfPage, PdfPageLabel, PdfDiagram, PdfPuzzle, SourceTitle), and before the first move the statement in the book's language: the side to move and the number, then where it is (White to move (№ 185). Page 275 · diagram 1 of 6). With dialect chessbase (plan A9-N10c) that comment opens with ChessBase's training question, in the form the D18 session saw ChessBase 26 read and write: {[%tqu \"Pt\",\"Brancas jogam (№ 185).\",\"\",\"\",\"d1d8\",\"\",10] Pág. 275 · diagrama 1 de 6}, the language (ChessBase's tabs En, De, Fr, Es, It, Ne, Pt; any other language En, its text left as it is), the question (the side to move and the number), two empty fields and one answer: the main line's first move as its two squares, empty feedback and the score 10; the rest of the statement follows it. In the question and that rest \" is written as ', [ and ] as ( and ), a control character as a space. An exercise whose first move castles or promotes (not seen in ChessBase) is written without the command and listed in training_left_out. Standard and lichess PGN, and comments none, write no command. Reply as chess_export_pgn, plus exercises (each written: page and diagram from 1, number, moves of its main line), exercises_left_out (each numbered diagram not written: page, diagram, number, reason no_solution, no solution read, or no_position, none to start from) and training_left_out (dialect chessbase: each exercise written without the training question: page, diagram, number, reason castling or promotion, or no_move, a first move its position does not have; null when no training question is written). The document is not changed.")
            .with(chess_export_exercises_schema()),
        t("chess_export_anki", "Export a chess book's exercises as Anki cards", "Chess ▸ Export ▸ Exercises for Anki (plan A9-N10b): the exercises chess_export_exercises writes (the same rule, the same reading of pages, corrections, OCR and the book's PGN), as a text file at out that Anki's File ▸ Import reads, in the form Anki's manual gives for text files: the headers #separator:tab, #html:true and #tags: with the pictures' prefix, then a line per exercise, its two fields separated by a tab. Front: the diagram's picture as <img src=\"…\">, a line break and the statement (White to move (№ 185). Page 275 · diagram 1 of 6. …); back: the solution's main line in SAN (1.Qh5 Nf6 2.Qxf7#, 1...Qf1# when Black moves first). The book's &, <, > and \" are written as entities and a tab or line break as a space, so no field is quoted. The pictures, a PNG per exercise of diagram_px pixels drawn from the position its solution starts from and from the side the book prints it, with the export's pieces and board_theme, go to the folder <out's name>_diagrams beside out: the user copies them into Anki's collection.media folder, with no subfolder. Their names are the same on every run and safe everywhere: the title's ASCII letters and digits in lower case (other characters as -, at most 40; a title with other letters or longer adds 8 hex digits of its SHA-256), the page and the diagram (puzzles-p0007-1.png). Anki matches an imported line to its notes by the front, so importing the file again updates the cards. No note type or deck is named: Anki's import dialog asks. A picture that cannot be drawn leaves its card with the FEN, said in notes. Reply as chess_export_exercises, plus image_dir (the pictures' folder, relative as out) and diagrams_drawn (the pictures written). The document is not changed.")
            .with(chess_export_anki_schema()),
        t("chess_export_worksheet", "Export a chess book's exercises as a sheet to print", "Chess ▸ Export ▸ Exercise sheet (PDF) (plan A9-N12a; the format in the Export dialog is still to come): the book's numbered diagrams as a new PDF at out, the book left as it is. A4 (or letter, paper) pages of per_page diagrams (4, 6 or 9), each drawn as Redraw draws a board (vector paths, the export's pieces and board_theme), from the side the book prints it, and captioned Nº 185 · p. 40 · White to move: the number the book prints, the page as the book numbers it (its /PageLabels, else the numbers it prints), the side to move of the position to solve in the book's language (text_lang to say the book's, caption_lang to choose the captions' alone); then, with solutions (the default), the key in the order of the numbers, a line each, Nº 185 · p. 40: 1.Qh5 Nf6 2.Qxf7#. The exercises are chess_export_exercises' (the same rule); a numbered diagram whose solution was not read is on the sheet too, from the position it shows, and the key says solution not read, and side to move assumed when it was (decision D30); one with no position to start from is left out and listed. Text is Helvetica, a key entry in one language; a caption or key entry Helvetica cannot write uses this build's own font when one draws it, else is written in English (in_english counts them). At most 10,000 exercises (over counts the rest); none (no numbered diagram with a position on the pages read) is refused, and no file is written. The sheet has its own /ID, the title and the book's language. Read as every export reads (the book's PGN, the user's games_pgn, the corrections, cache). Returns out, bytes, pages, diagram_pages, key_pages, per_page, paper, exercises (page and diagram from 1, number, caption, solution or null, side_assumed, from_black), exercises_left_out, over, in_english, pieces, needs_ocr, notes, corrections, reference_kept and cache. out stays inside --root and is never the open document's file or a file this call reads unless overwrite.")
            .with(chess_export_worksheet_schema()),
        t("chess_status", "Chess model status", "Whether the user's chess models are available (none ship with PdfCraft): the piece model reads drawn and scanned diagrams, the glyph model chess text. Each is loaded, missing or invalid (with the reason). models_dir looks in that folder instead of PDFCRAFT_MODELS and beside the executable. Also says where the piece set for drawing diagrams comes from (PDFCRAFT_CHESS_PIECES, a pieces folder of images beside the executable, an installed Chess Merida, or plain geometric pieces), and piece_leftovers: folders a replaced piece set left beside the sets in that pieces folder (an import's .<name>.import-… staging folder that stopped, or an old .<name>.old-… set kept aside because it held a folder of its own), never offered as sets. Diagrams in chess fonts are read without any model. edition, version and build say which PdfCraft answers: edition the chess edition's own release number (shown first in About and --version), version upstream PdfCraft's, and build the short commit and date the release script built (or dev), so builds kept side by side can be told apart.")
            .ro()
            .with(schema(json!({ "models_dir": models_dir() }), &[])),
        t("chess_pieces", "Chess piece sets", "The piece sets that can be chosen on this machine, as Preferences ▸ Chess pieces lists them: automatic, the sets PdfCraft ships (with author and licence), diagram fonts in the fonts folder beside the executable and the chess diagram fonts installed (each family once), folders of piece images in the pieces folder beside the executable (a folder missing pieces says which), and plain shapes. Each has its preferences token and, where the chess tools take it, the value of their pieces argument. environment says whether PDFCRAFT_CHESS_PIECES is set, which takes precedence over any choice.")
            .ro()
            .with(schema(json!({}), &[])),
        t("chess_pieces_import", "Import chess piece sets", "Preferences ▸ Chess pieces ▸ Import: copies a folder of twelve piece images (wK to bP, SVG or PNG) or the piece sets a saved web page carries inside it (data:image/svg+xml values keyed wK to bP, plain or base64; a page that fetches its pieces from the web has none) into into, one folder per set (default: the pieces folder beside the executable; needed when files are confined, by --root or the automation roots), each with an ORIGIN.txt saying where it came from and that its licence is unknown, for personal use only. Every piece is read first (an SVG may not point at another file) and nothing is written unless all read. A set of that name already there is replaced only with replace; otherwise the reply lists it under exists and imports nothing. Returns imported (name, folder and the preferences token of each). A font file, or a folder of fonts with no piece images (DiagPDF's Fonts, say), is a font import instead: the chess fonts among them are copied as they are into into (default: the fonts folder beside the executable), the diagram fonts PdfCraft knows (each a piece set) and the figurine and sign fonts the exports write moves with; other fonts are passed over, and so is a second font of a family already taken. A different file of the same name already there is replaced only with replace (exists lists them); an identical one is left. Returns fonts (name, file, use: pieces or figurines, and the preferences token of a piece font).")
            .with(schema(
                json!({
                    "from": path_arg(),
                    "into": { "type": "string", "description": "The folder to import into (relative to --root when set)." },
                    "replace": { "type": "boolean", "description": "Replace sets, or font files, of the same name already in into (default false)." },
                }),
                &["from"],
            )),
        t("chess_game", "Play through a chess game", "Chess ▸ Board without the interface: set up a game from fen (a position; the standard start without it) or pgn (its first game: tags, moves, variations, comments and glyphs; a FEN tag gives its start), play moves (SAN as books print it, or UCI such as e2e4 and e7e8q) after the end of its main line, then show the position at ply (moves from the start along the main line; default its end). An illegal move stops the moves there and is returned as stopped (the first one, in pgn or moves). Returns the position shown (fen, side_to_move, in_check, outcome: ongoing, checkmate, stalemate or fifty_moves, legal_moves in SAN), start_fen, ply, plies (the main line's length), movetext, the game as pgn, and header: what the move list shows above and after the moves (white, white_elo, black, black_elo, event, site, date as far as it is known, round, each null when its tag says nothing, as PGN's ?; and result: 1-0, 0-1, 1/2-1/2, or * while the game goes on, as read, which the board never writes over; board_result: what the board says at the end of the main line, 1-0 or 0-1 for a mate, 1/2-1/2 for a stalemate, null while the game goes on). No document is read or changed.")
            .ro()
            .with(schema(
                json!({
                    "fen": { "type": "string", "maxLength": 256, "description": "The start position. Not with pgn." },
                    "pgn": { "type": "string", "maxLength": 1048576, "description": "A game in PGN. Not with fen." },
                    "moves": { "type": "array", "maxItems": 2000, "items": { "type": "string", "maxLength": 32 }, "description": "Moves to play after the main line's end, in SAN or UCI." },
                    "ply": { "type": "integer", "minimum": 0, "description": "Show the position this many moves into the main line." },
                }),
                &[],
            )),
        t("chess_mate", "Solve a mate in n", "A problem's stipulation checked without the interface (plan A9-N4): every key of a mate in n (1 to 3) for the side to move in fen (White when the FEN does not say), by an exact search within budget positions played (200,000 by default, at most 5,000,000; about a microsecond each in a release build), as chess problems are solved: castling is allowed as the FEN's rights say (a reading infers them from where the kings and rooks stand) and en passant only on the FEN's square. side: white or black plays the keys whatever the FEN says; both solves for each side the position is legal with and says which mates (one, both or neither). Returns n, side, keys (SAN, every first move that mates in at most n against any defence), shortest (the fewest moves a key mates in), unique (one key, proved), cooked (more than one), no_mate (none, proved), best_try and refutation (with no key: the first move the fewest defences refute and one of them), castles (a key castles), nodes and exhausted (the budget ran out: keys may be missing and no_mate is not claimed); with side both, mates (white, black, both, neither or unknown) and reports, one per side solved. No document or file is read.")
            .ro()
            .with(schema(
                json!({
                    "fen": { "type": "string", "maxLength": 256, "description": "The position." },
                    "n": { "type": "integer", "minimum": 1, "maximum": 3, "description": "Mate in this many moves." },
                    "side": { "type": "string", "enum": ["white", "black", "both"], "description": "Who plays the keys: the FEN's side by default." },
                    "budget": { "type": "integer", "minimum": 1, "maximum": 5000000, "description": "Most positions played (200,000 by default)." },
                }),
                &["fen", "n"],
            )),
        t("chess_position_find", "Find a position in the book", "Chess ▸ this position in the book, without the interface (plan A9-N3; in the app, the Board tab's In the book (n)): where the position of fen (the start position without it), or of moves (SAN or UCI) played from there, stands in what is already read of doc, and nowhere else. In the book's PGN (reference_pgn, else the one kept for doc in reference_store unless reference is false), through its index: every move that leads to the position in every game (game, 1-based, and its name, node, move as numbered and written, main_line or a variation, and transposition: reached by another sequence of moves than the first one found), with total, lines (the different sequences) and transpositions (lines - 1). Among the diagrams already read: those read in this session (with any settings) and those kept on disk in cache (the app's folder of readings by default, only read; outside the root it is not looked at and read.cache_outside_root says so), with the scan settings and models_dir they were read with: page and index (1-based), side_assumed (only the pieces were compared) and from_disk. With any_side, the pieces alone are compared. At most max of each kind are listed (100 by default, at most 1,000), all are counted (occurrences). It never reads a page: read says what was looked at (pgn, pages, pages_read, from_disk) and read.nothing, with why, when nothing of the book is read, which is not the same as not in the book. Refused for a document that does not allow copying.")
            .ro()
            .with(schema(
                {
                    let mut props = chess_props(true);
                    if let Some(o) = props.as_object_mut() {
                        o.remove("pages");
                        let extra = json!({
                            "fen": { "type": "string", "maxLength": 128, "description": "The position (or where moves start from; the start position without it)." },
                            "moves": { "type": "array", "maxItems": 2000, "items": { "type": "string", "maxLength": 16 }, "description": "Moves in SAN or UCI played from fen or the start: the position they reach is looked for." },
                            "any_side": { "type": "boolean", "description": "Compare the pieces alone, whoever is to move (default false: a reading that assumed its side is compared by its pieces anyway)." },
                            "max": { "type": "integer", "minimum": 1, "maximum": 1000, "description": "Most occurrences listed of each kind (default 100); all are counted." },
                            "reference_pgn": { "type": "string", "description": "The book's own PGN (relative to --root when set; without it, the one kept for doc, see reference)." },
                            "cache": { "type": "string", "description": "A file path to the readings' folder, only read (relative to --root when set). Default: the app's own." },
                        });
                        if let Value::Object(extra) = extra {
                            o.extend(extra);
                        }
                        insert_kept_reference(o);
                    }
                    props
                },
                &["doc"],
            )),
        t("chess_move_at", "Printed move at a point", "Chess ▸ the printed move under a point of a page, without the interface (plan A9-N1): what a double-click on it in the app opens on the board. Page page is read alone as the app's Text tab reads it (its text layer; with chess OCR when the book's origin is Scanned, or as ocr says: auto, off or all), with the diagram corrections kept for doc unless corrections is false and the scan settings and models_dir as chess_document takes them, and the move whose box holds the point is found. x and y are points from the top-left of the displayed page (as page_render draws it at 72 dpi), turned into PDF user space through the page's crop box and rotation as the app's double-click turns the pointer. Returns page, point, user (the point in user space, y up), on_page, found, move (null when no move's box holds the point: prose, the gap between two moves, a margin, a point off the page; else block and inline, from 0, as chess_document's JSON indexes them, text as printed, number, san, status, fen: the position after it when it was played, game (1-based), rect: its box in user space, and opens: whether the app's double-click opens a game from it, which it does for a move played and for one with no position on its page alone, whose game the pages before may hold), read (moves on the page, ocr, needs_ocr, notes) and corrections. A point that is not a finite number, or a page out of range, is refused. The document is not changed.")
            .ro()
            .with(schema(
                {
                    let mut props = chess_props(true);
                    if let Some(o) = props.as_object_mut() {
                        o.remove("pages");
                        let extra = json!({
                            "page": { "type": "integer", "minimum": 1, "description": "The page, from 1." },
                            "x": { "type": "number", "description": "Points from the left of the displayed page." },
                            "y": { "type": "number", "description": "Points from the top of the displayed page." },
                            "ocr": { "type": "string", "enum": ["auto", "off", "all"], "description": "Chess OCR of the page image instead of its text layer: off reads the layer, all reads the image, auto reads the image where the layer is poor or missing. Default: as the app's Text tab, all for a book whose origin is Scanned, else off." },
                        });
                        if let Value::Object(extra) = extra {
                            o.extend(extra);
                        }
                    }
                    insert_corrections(&mut props);
                    props
                },
                &["doc", "page", "x", "y"],
            )),
        t("chess_pattern_find", "Find positions by material and pawns", "Chess ▸ positions of the book by material and pawn structure, without the interface (plan A9-N16a; the filter in the Board's In the book list is still to come): what is already read of doc, and nothing else, held to material, a signature such as KRP-KR (White's pieces, a dash, Black's, each in the order K Q R B N P; either_side takes the colours swapped too, so KRP-KR also finds KR-KRP), and to pawns (doubled: a file with two pawns of a side or more; isolated: a pawn with no pawn of its side on a file beside; passed: a pawn with no pawn of the other side ahead of it on its file or a file beside; held by pawns.side, white, black or either, one side holding every trait asked; with either_side, the side is the one holding the material, swapped with it). Each side of a signature has its king (K-K at least). Opposite castling and the game's phase are left out until they have an exact definition (decision D32). In the book's PGN (reference_pgn, else the one kept for doc in reference_store unless reference is false), each game the index holds is played again once (played says how many), every line: the positions after a move (not the one a game is set up from) in a row of one line that match are one stretch, its first and last move as numbered (34.Rd1, 51...Kg7), main_line or a variation, and how many positions; listed game by game, the main line first, counted by game (games). Among the diagrams already read: those read in this session (any settings) and those kept on disk in cache (the app's folder by default, only read; outside the root it is not looked at), with page, page_label (its /PageLabels), index (1-based), side_assumed and from_disk. At most max of each kind are listed (100 by default, at most 1,000), all are counted (found). It never reads a page: read says what was looked at, and read.nothing, with why, when nothing of the book is read, which is not the same as none in the book. Refused for a document that does not allow copying.")
            .ro()
            .with(schema(
                {
                    let mut props = chess_props(true);
                    if let Some(o) = props.as_object_mut() {
                        o.remove("pages");
                        let extra = json!({
                            "material": { "type": "string", "maxLength": 48, "description": "A material signature: White's pieces, a dash, Black's, each in the order K Q R B N P (KRP-KR, KQ-KR)." },
                            "either_side": { "type": "boolean", "description": "The material with the colours swapped matches too (default false)." },
                            "pawns": {
                                "type": "object",
                                "description": "Pawn traits a position must have, one side holding all those asked.",
                                "properties": {
                                    "doubled": { "type": "boolean", "description": "A file with two pawns of the side or more." },
                                    "isolated": { "type": "boolean", "description": "A pawn with no pawn of its side on a file beside." },
                                    "passed": { "type": "boolean", "description": "A pawn with no pawn of the other side ahead of it on its file or a file beside." },
                                    "side": { "type": "string", "enum": ["white", "black", "either"], "description": "The side that holds them (default either)." },
                                },
                                "additionalProperties": false,
                            },
                            "max": { "type": "integer", "minimum": 1, "maximum": 1000, "description": "Most finds listed of each kind (default 100); all are counted." },
                            "reference_pgn": { "type": "string", "description": "The book's own PGN (relative to --root when set; without it, the one kept for doc, see reference)." },
                            "cache": { "type": "string", "description": "A file path to the readings' folder, only read (relative to --root when set). Default: the app's own." },
                        });
                        if let Value::Object(extra) = extra {
                            o.extend(extra);
                        }
                        insert_kept_reference(o);
                    }
                    props
                },
                &["doc"],
            )),
        t("chess_pgn_edit", "Edit a chess game's moves", "Chess ▸ Board ▸ moves, without the interface: start from game (0-based, 0 by default) of pgn, which may hold several (at most 256, cut as chess_games cuts them; an index past the last is refused), or from fen (the standard start without either) and apply ops in order, each at an address: main:<n> is the main-line move after which the absolute half-move is n (2·(move number−1), plus 1 when Black is to move; the start's own when nothing was played, so main:0 from the standard start and main:35 from a FEN \"… b - - 0 18\"), path:<i.j.k> the move reached by those reply indices from the start (0 continues the line, 1 is the first variation; path: is the start). Ops: play {at, moves: SAN or UCI, a reply already there is followed}; comment {at, text} and comment_before {at, text} (set, at most 65,536 bytes); nag {at, code} (set the PGN code as given; ↑ after a Black move is 37); play_null {at} (a null move, written --: the side to move passes, to show the other side's threat; refused in check), move_variation {at, to: up or down} (a variation changes places with the one before or after it at its fork; the line itself never moves), diagram {at, on? (true by default)} (mark the move for a diagram, $220, or take the mark off); promote_one {at} (a variation up one place), make_main {at} (its line becomes the main line), demote {at} (a first reply down to second), delete_variation {at} (a variation and its moves), cut {at} (every move after at); back {at?, n? (1 by default)} and forward {at?, n?} (step through the game from at, the move shown without it: forward retraces the moves last stepped back over, into a variation when that is where they were, and otherwise follows the first reply; the entry says how many moves it moved); choose {at?, index} (step forward into reply index: 0 continues the line, 1 is its first variation; remembered as the line forward follows); next_variation {at?} and prev_variation {at?} (go to the first move of the next or previous variation in reading order, the order the notation writes them, into and out of variations and across the main line; prev from inside a variation goes to its first move; the entry says whether it moved); graft {at, mode: follow (as a variation, the default), line (a new move becomes the first reply and demotes the old one) or comment (the items as text on at), items: [{item: move, san (English SAN), ply?, bold?} | {item: nag, code (White's; the side's code is applied)} | {item: comment, text, before?} | {item: open} | {item: close} | {item: result}]}, which reports what was played, where it stopped and why, the moves added, parentheses that did not balance, glyphs and comments with no place, and the leftover text; capture {at (the current move), text (a selection of move text as printed: numbers, prose, brackets), lang? (en by default), mode? (auto, the default: bold first move = the main line, else a variation of the nearest line that takes it; line; variation (of the main line); subvariation; comment; comment_before), bold_runs? ([start, end) character ranges of text in bold), apply? (chosen, the default; auto: only when no preview is needed; never; renumber: the Renumber choice)}, which reads the text from every place it could go (on the current move's line and each line outward, at the move its first number names), scores each by the moves played, and reports every candidate (anchor, line, mode, played, stops, reasons, movetext), the chosen one, renumber (the index of the Renumber choice, not a place: when the first printed number names no place where a move without one goes, the text read from there with every number moved alike, so its moves take the game's numbers, its candidate saying shifted (moves) and renumbering {printed, played}; a game with no moves at move 1 takes the text's number at its start instead; chosen only when no place plays a move), needs_preview with its reasons (ambiguous, incomplete, outer_line, tip_extension, renumber, implied_close, demotes, no_fit, too_long) and whether it was applied. Each op adds a report entry with ok and path (the move shown after it); a refused op adds ok: false with the error, changes nothing and stops the list. Returns pgn (the game edited only, in lines of at most 79 characters) and movetext (on one line), written as variations, comments and nags say (everything by default), report, applied (the ops done), current_path, games (how many games pgn holds; 0 without pgn), game (the one edited), pgn_stopped (the first move of that game that could not be played, whose line ends there), pgn_stop_reason (why: illegal, ambiguous, too_long past 10,000 moves, or too_deep) and pgn_warnings (what the reading noted: kind orphan_variation, a variation with no move before it to replace, or too_deep, nested past 32 levels, each kept as a comment where it stood instead of read; or non_standard, a move or glyph written as books print it, such as e8Q, Nf3± or e.p., read so; or what the reading had to change, never in silence: comment_cut (past 65,536 bytes), tag_cut (past 256 bytes), tags_dropped (past 64, no value, or a bad name), nag_dropped (no move before it, a code PGN has none for, or past 8 on a move), result_ignored, fen_repaired (castling rights, en-passant square, clock or move number made legal), result_mismatch (the Result tag, kept, says another result than the board at the end of the main line: a mate or a stalemate); at, the address of the move it is on). A game of a Variant other than Standard or From Position is refused with its name. The rest of a line after a move that could not be played is kept as a comment where it stopped. No document or file is read or changed.")
            .ro()
            .with(schema(
                {
                    let mut props = json!({
                    "fen": { "type": "string", "maxLength": 256, "description": "The start position. Not with pgn." },
                    "pgn": { "type": "string", "maxLength": 1048576, "description": "One game or several in PGN. Not with fen." },
                    "game": { "type": "integer", "minimum": 0, "description": "The game of pgn to edit, 0-based (the first by default). Only with pgn." },
                    "ops": {
                        "type": "array",
                        "maxItems": crate::chess_pgn::MAX_OPS,
                        "description": "The operations, applied in order. 20,000 moves and items at most in all, and fewer operations for a long game: 2,000,000 divided by its moves, the ones played included (200 at 10,000).",
                        "items": {
                            "type": "object",
                            "properties": {
                                "op": { "type": "string", "enum": ["play", "comment", "comment_before", "nag", "play_null", "move_variation", "diagram", "promote_one", "make_main", "demote", "delete_variation", "cut", "back", "forward", "choose", "next_variation", "prev_variation", "graft", "capture"] },
                                "at": { "type": "string", "maxLength": 65536, "description": "main:<half-move> or path:<i.j.k>. Optional for back, forward, choose, next_variation and prev_variation (the move shown)." },
                                "n": { "type": "integer", "minimum": 1, "description": "back, forward: how many moves (1 by default)." },
                                "index": { "type": "integer", "minimum": 0, "description": "choose: the reply to step into (0: the line, 1: its first variation…)." },
                                "moves": { "type": "array", "maxItems": 2000, "items": { "type": "string", "maxLength": 32 } },
                                "text": { "type": "string", "maxLength": 65536, "description": "A comment (65,536 bytes at most), or the text a capture reads (65536)." },
                                "code": { "type": "integer", "minimum": 1, "maximum": 255 },
                                "mode": { "type": "string", "enum": ["follow", "line", "comment", "auto", "variation", "subvariation", "comment_before"], "description": "graft: follow, line or comment. capture: auto, line, variation, subvariation, comment or comment_before." },
                                "lang": { "type": "string", "maxLength": 16, "description": "capture: the language the text's piece letters are in (en, pt, de, …). English by default." },
                                "bold_runs": {
                                    "type": "array",
                                    "maxItems": crate::chess_pgn::MAX_BOLD_RUNS,
                                    "description": "capture: the character ranges [start, end) of text set in bold.",
                                    "items": { "type": "array", "minItems": 2, "maxItems": 2, "items": { "type": "integer", "minimum": 0 } },
                                },
                                "apply": { "type": "string", "enum": ["chosen", "auto", "never", "renumber"], "description": "capture: apply the chosen place (the default), only when no preview is needed (auto), never, or the Renumber choice (renumber: the moves take the game's numbers)." },
                                "to": { "type": "string", "enum": ["up", "down"], "description": "move_variation: which way the variation moves." },
                                "on": { "type": "boolean", "description": "diagram: mark the move (true, the default) or take the mark off." },
                                "items": {
                                    "type": "array",
                                    "maxItems": 4096,
                                    "items": {
                                        "type": "object",
                                        "properties": {
                                            "item": { "type": "string", "enum": ["move", "nag", "comment", "open", "close", "result"] },
                                            "san": { "type": "string", "maxLength": 32 },
                                            "ply": { "type": "integer", "minimum": 0 },
                                            "bold": { "type": "boolean" },
                                            "code": { "type": "integer", "minimum": 1, "maximum": 255 },
                                            "text": { "type": "string" },
                                            "before": { "type": "boolean" },
                                        },
                                        "required": ["item"],
                                    },
                                },
                            },
                            "required": ["op"],
                        },
                    },
                });
                    if let Some(o) = props.as_object_mut() {
                        for (name, prop) in pgn_style_props() {
                            o.insert(name.into(), prop);
                        }
                    }
                    props
                },
                &["ops"],
            )),
        t("chess_glyph_sample", "Save a corrected chess character for retraining", "Chess ▸ PGN toolbar ▸ Collect corrected characters for retraining, without the interface: render the box rect of page again (from the top-left of the displayed page, in points, as chess_read_area's alternatives give a character's box; at most 72 pt a side) at dpi (300 by default, kept between 100 and 300), padded with white to a square and scaled to a 32 x 32 gray PNG (the picture the app saves), and write it as <folder>/<class folder>/<confidence in thousandths, 4 digits>_<16-digit hash of the document's bytes>_p<page, 4 digits>_<n>.png, the layout of ChessVisionOFF's review queue (revisao_ocr): the class folder is text's class as ChessVisionOFF names it (upper_A, lower_a, digit_1, sym_<code point> for any other character such as sym_9816 for a knight figurine, ligature_<text> or ligature_hex_<code points> for several), n counts up from 1 past the files there (nothing is overwritten), and the file is written atomically. text is the corrected reading (1 to 16 characters); confidence is the model's probability for what it had read, 0 to 1 (0 by default). Refused for a document that does not allow copying, and for an encrypted one unless allow_encrypted (the sample is written unencrypted). folder is confined to --root, and so is the file finally written. One session (one server or script run) writes at most 10,000 samples and 16 MiB of them; a call past either is refused and writes nothing. Returns path, class, name, side (32) and bytes. Nothing is trained and the document is not changed.")
            .with(schema(
                json!({
                    "doc": doc(),
                    "page": { "type": "integer", "minimum": 1 },
                    "rect": { "type": "array", "items": { "type": "number" }, "minItems": 4, "maxItems": 4, "description": "[x0, y0, x1, y1]: the character's box in points from the top-left of the displayed page." },
                    "text": { "type": "string", "minLength": 1, "maxLength": 64, "description": "What the character is (the corrected reading), 1 to 16 characters." },
                    "confidence": { "type": "number", "minimum": 0, "maximum": 1, "description": "The model's probability for its first reading (default 0): the most doubtful sort first." },
                    "dpi": { "type": "number", "minimum": 72, "maximum": 600, "description": "The resolution the area was read at (default 300; kept between 100 and 300)." },
                    "folder": { "type": "string", "description": "A file path to the folder of samples, the review queue's root (relative to --root when set)." },
                    "allow_encrypted": { "type": "boolean", "description": "Write a sample of an encrypted document (unencrypted). Default false." },
                }),
                &["doc", "page", "rect", "text", "folder"],
            )),
        t("chess_correction_list", "List a document's chess diagram corrections", "Chess ▸ Diagrams ▸ corrections kept on disk, without the interface (plan A8): the corrections of doc in the folder store (the app's own by default, as the app keeps them; confined to --root), one JSON file per document named by a hash of its keys and found again by its first file identifier, the hash of its path or its name and size, so saving, renaming or moving it keeps them. Each correction is found in the document as it is now by its page's fingerprint (a hash of the page's content streams and images as stored, which saving keeps): located is same (its page, unchanged), moved (pages were inserted or removed before it; page is where it is now), changed (its page by number, whose content changed) or orphan (its page is gone; page null). Returns file, read_only (a file of a newer version, never written), skipped (corrections that could not be read, left out), unreadable (a file that could not be read, left as it is, and why), set_aside (null: reading never renames), old_lock_only, count, orphans and corrections (uid, page 1-based now, located, recorded_page, rect: the diagram's box as fractions of the crop box [x0, y0, x1, y1], y up; fen, kind: corrected or verified, original_fen: the reading it replaced, at: seconds since 1970, rev). Only doc's corrections are listed; the file keeps no text or picture of the document and its path only as a hash. Nothing is changed: read access to the folder is enough, and a folder that is not there holds none.")
            .ro()
            .with(schema(json!({ "doc": doc(), "store": { "type": "string", "description": "A file path to the corrections folder, one file per document (relative to --root when set). Default: the app's own corrections folder (chess/corrections in its data folder, where the app keeps them); with --root or the automation roots it must be inside them, else reading finds none (outside_root) and changing is refused: give store." }, }), &["doc"])),
        t("chess_correction_set", "Keep a chess diagram's correction", "Chess ▸ Diagrams ▸ keep a correction on disk, without the interface (plan A8): scan page of doc for its diagrams (read too, with models_dir as chess_read takes it), and keep diagram index (1-based, in reading order) as kind: corrected (fen, the corrected position, required) or verified (the reading was right: fen defaults to the reading's position; refused for a diagram that was not read and no fen). The correction is the diagram's box as fractions of the page's crop box, the page and its fingerprint, the position and the reading it replaced, in the folder store (the app's own by default, as the app keeps them; confined to --root). A diagram already corrected (the same page, boxes overlapping by an intersection over union of 0.7 or more) gets its next revision, keeping its uid; another gets a new uid. The file is read, changed and written under a lock in the folder (corrections.flock, held by the system, and corrections.lock for earlier builds), through a staging file renamed over it, so two writers keep both changes; a file of a newer version is refused and left as it is, and one that cannot be read is set aside as …bad first. Refused for a document that does not allow copying, and for an encrypted one unless allow_encrypted (the store keeps it unencrypted). Returns uid, page, index, rect, fen, kind, legal (whether the position can start a game), rev, file, read_only, skipped, unreadable, set_aside and old_lock_only (the folder has no file locks: only the earlier builds' lock held it). The document is not changed.")
            .with(schema(
                json!({
                    "doc": doc(),
                    "page": { "type": "integer", "minimum": 1 },
                    "index": { "type": "integer", "minimum": 1, "description": "The diagram on the page, 1-based in reading order (as chess_detect lists them)." },
                    "fen": { "type": "string", "maxLength": 512, "description": "The position (a FEN; a placement alone means White to move). Required for corrected." },
                    "kind": { "type": "string", "enum": ["corrected", "verified"], "description": "corrected (default) or verified: the reading was right." },
                    "models_dir": { "type": "string", "description": "A folder with the piece model, as chess_read takes it (relative to --root when set)." },
                    "store": { "type": "string", "description": "A file path to the corrections folder, one file per document (relative to --root when set). Default: the app's own corrections folder (chess/corrections in its data folder, where the app keeps them); with --root or the automation roots it must be inside them, else reading finds none (outside_root) and changing is refused: give store." },
                    "allow_encrypted": { "type": "boolean", "description": "Keep it for an encrypted document, in the store unencrypted (default false: refused). Never for a document that does not allow copying." },
                }),
                &["doc", "page", "index"],
            )),
        t("chess_page_verify", "Mark a page's chess diagrams as checked", "Chess ▸ Diagrams ▸ Mark the page as checked, without the interface (plan A8): scan page of doc and read its diagrams (models_dir as chess_read takes it), and keep every diagram read with confidence (its reading passed the gate) that has no correction yet as verified, with its reading's position, in the folder store (the app's own by default, as the app keeps them; confined to --root), as chess_correction_set kind verified would. The others are left for a person to check one by one, never accepted in bulk: kept (a correction is kept for it already), review (read with a doubt or a repair), unread (not read, or no piece model) or error. Refused for a document that does not allow copying, and for an encrypted one unless allow_encrypted. Returns page, verified (index, uid, fen, rev), left (index, why) and file. The document is not changed.")
            .with(schema(
                {
                    let mut props = chess_props(true);
                    if let Some(o) = props.as_object_mut() {
                        o.remove("pages");
                        o.insert("page".into(), json!({ "type": "integer", "minimum": 1, "description": "The page whose diagrams to mark as checked." }));
                        o.insert("store".into(), json!({ "type": "string", "description": "A file path to the corrections folder, one file per document (relative to --root when set). Default: the app's own corrections folder (chess/corrections in its data folder, where the app keeps them); with --root or the automation roots it must be inside them, else reading finds none (outside_root) and changing is refused: give store." }));
                        o.insert("allow_encrypted".into(), json!({ "type": "boolean", "description": "Keep them for an encrypted document, in the store unencrypted (default false: refused). Never for a document that does not allow copying." }));
                    }
                    props
                },
                &["doc", "page"],
            )),
        t("chess_correction_delete", "Delete a chess diagram's correction", "Chess ▸ Diagrams ▸ delete a correction kept on disk, without the interface (plan A8): mark correction uid of doc deleted in the folder store (the app's own by default, as the app keeps them; confined to --root), leaving a tombstone with the next revision so a copy merged later never brings it back. Refused for a uid doc's corrections don't have live (see chess_correction_list) and for a file of a newer version. Returns uid, deleted and file. The document is not changed.")
            .with(schema(json!({ "doc": doc(), "uid": { "type": "string", "maxLength": 512 }, "store": { "type": "string", "description": "A file path to the corrections folder, one file per document (relative to --root when set). Default: the app's own corrections folder (chess/corrections in its data folder, where the app keeps them); with --root or the automation roots it must be inside them, else reading finds none (outside_root) and changing is refused: give store." }, }), &["doc", "uid"])),
        t("chess_reference_set", "Keep a book's PGN with its document", "Chess ▸ Load the book's PGN, without the interface (plan Carregar PGN do livro, R5): read the PGN at path (at most 32 MiB and 4,096 games, indexed to a million moves and 22 MiB of index, about 250,000 moves, past which the rest is left out and cut says which cap; refused when no game can be read from it; a byte order mark is dropped, and each line that is not UTF-8 is read as Windows-1252, the Latin-1 the PGN standard names) and keep a copy of it for doc in the folder store (the app's own by default, as the app keeps them; confined to --root), one JSON file per document named and found as the diagram corrections are (its first file identifier, the hash of its path, or its name and size), so saving it as another file keeps it (doc_save): <hash>.reference.json, format version 2 (the <hash>.json an earlier build keeps is read and merged, the later PGN winning, and never written). In place of the PGN kept before (replaced). Refused for a document that does not allow copying, and for an encrypted one unless allow_encrypted (the store keeps it unencrypted). The copy has the text, its hash and size, the PGN's file name (never its path), when it was kept and its games and moves; chess_document, chess_diagram_states and chess_export_pgn use it when not given reference_pgn. Written under a lock in the folder (reference.flock, held by the system), through a staging file renamed over the old one; a file of a newer version is refused and left as it is, and one that cannot be read is set aside as …bad first. The same PGN kept again keeps the decisions made against it in the app, also when a build before this one kept it with replacement characters for its accents. Returns file, kept, name, bytes, hash, at, games, moves, stopped_games (games whose moves stop before their end), encoding (how the file was read: utf-8, utf-8 with BOM, windows-1252 or mixed), cut (null, or games, moves or memory), read_only, skipped (decisions that could not be read, left out), unreadable, set_aside, old_lock_only and replaced. The document is not changed.")
            .with(schema(json!({ "doc": doc(), "path": { "type": "string", "description": "The book's PGN (relative to --root when set)." }, "reference_store": { "type": "string", "description": "A file path to the folder of the books' PGNs, one file per document (relative to --root when set). Default: the app's own folder of the books' PGNs (chess/reference in its data folder, where the app keeps them); with --root or the automation roots it must be inside them, else reading finds none (outside_root) and changing is refused: give reference_store." }, "allow_encrypted": { "type": "boolean", "description": "Keep it for an encrypted document, in the store unencrypted (default false: refused). Never for a document that does not allow copying." }, }), &["doc", "path"])),
        t("chess_reference_status", "Show the book's PGN kept for a document", "Chess ▸ the book's PGN kept for doc in the folder store (the app's own by default, as the app keeps them; confined to --root), without reading it: file, kept, name (the PGN's file name), bytes, hash, at (seconds since 1970), games, moves, decisions (how many moves in conflict were decided, in the app or by chess_reference_decide: the book's move or the PGN's), read_only (a file of a newer version, read but never written), skipped (decisions that could not be read, left out), unreadable (a file that could not be read, left as it is, and why), set_aside (null: reading never renames) and old_lock_only. Nothing is changed: read access to the folder is enough, and a folder that is not there keeps none.")
            .ro()
            .with(schema(json!({ "doc": doc(), "reference_store": { "type": "string", "description": "A file path to the folder of the books' PGNs, one file per document (relative to --root when set). Default: the app's own folder of the books' PGNs (chess/reference in its data folder, where the app keeps them); with --root or the automation roots it must be inside them, else reading finds none (outside_root) and changing is refused: give reference_store." }, }), &["doc"])),
        t("chess_evals", "List the engine's evaluations kept for a document", "Chess ▸ Board ▸ Analysis, the evaluations the app's engine analysis kept for doc (plan A9-N8), read without the interface: one file per document in the folder evals_store (the app's own by default, chess/evals in its data folder; confined to --root), <hash>.evals.json, found by the document's keys as the diagram corrections are. A position is its FEN's first four fields as the rules write them (pieces, side to move, castling, en passant), so the clocks and the moves that led there do not split it; each keeps the deepest evaluation made (as deep: the newest), at most 20,000 positions a document (past them the oldest goes). No tool runs an engine: this only reads. With fen, the evaluation of that position alone; else the newest first, at most limit (default and most 1000). Returns file, positions (how many are kept), max_positions, evals (position, depth, cp or mate for White, bound: exact, lower or upper, pv: the best line's first moves in UCI, engine: its name, at: seconds since 1970), truncated, read_only (a file of a newer version), skipped (evaluations that could not be read, left out), unreadable, set_aside and old_lock_only. A folder that is not there holds none; read access to it is enough. The document is not changed.")
            .ro()
            .with(schema(
                json!({
                    "doc": doc(),
                    "fen": { "type": "string", "description": "A position (FEN; only its first four fields count) to give the evaluation of." },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 1000, "description": "Most evaluations listed, the newest first (default 1000)." },
                    "evals_store": { "type": "string", "description": "A file path to the folder of the evaluations, one file per document (relative to --root when set). Default: the app's own folder (chess/evals in its data folder); with --root or the automation roots it must be inside them, else none is read (outside_root)." },
                }),
                &["doc"],
            )),

        t("chess_engine_review", "The book says against the engine says", "Chess ▸ the book's signs and captions held to the computation (plan A9-N17a; the app's Check with the engine… is still to come): read pages as chess_document does (the book's PGN, corrections and scan settings alike) and list each place where the book and the computation disagree, from what is kept only: the evaluations the app's engine kept for doc in evals_store (as chess_evals reads them; no tool runs an engine) and the mate solver's word on a caption's mate in n (plan A9-N4). Findings: refuted (a ! or !! that loses more than limits.refuted centipawns to the engine's best move, or lets a mate go), questioned (a ? or ?? that is the best move or loses less than limits.questioned), contradicted (an evaluation sign, =, ⩲, ±, +− or Black's, two bands or more from the engine's after the move: the bands' edges are limits.bands, so a +− is contradicted below +0.70), goal_contradicted (a caption's White to play and win held to a +− for the side to play, and draw to a =, mate in n beyond the solver's 3 moves to a mate found within n), other_solution (a numbered diagram whose second line, kept when the engine was asked for two, wins too), no_mate and many_keys (the solver's: source solver). An evaluation shallower than limits.min_depth judges nothing. A move the book's PGN plays is judged where the PGN plays it. Each divergence: page (from 1), page_label (as the book numbers it), move (block and inline) or diagram (from 1), printed, finding, source (engine or solver), book and computed (in English), nag, loss (centipawns; null for a mate lost), found (band and sign), eval (cp or mate for White), depth, engine, best (the engine's move instead and its eval), second, solver (n, best_try, refutation, keys) and side_assumed. Returns divergences (in reading order, at most 10,000; over counts the rest), count, findings and sources (counts), judged, not_judged (no_eval: an evaluation missing; shallow), limits (as used), evals (the store's file and positions, or outside_root), pages, needs_ocr, notes, corrections, reference and reference_kept. With out, the list is also written as CSV (format csv, the default: page, page_label, at, printed, finding, book, computed, eval, depth, best, engine, source) or a Markdown table (format markdown), confined to --root. The document is not changed.")
            .with(schema(
                {
                    let mut props = chess_props(true);
                    if let Some(o) = props.as_object_mut() {
                        o.insert("evals_store".into(), json!({ "type": "string", "description": "A file path to the folder of the evaluations, one file per document (relative to --root when set). Default: the app's own folder (chess/evals in its data folder); with --root or the automation roots it must be inside them, else nothing is read and evals.outside_root says so." }));
                        o.insert("limits".into(), json!({
                            "type": "object",
                            "description": "What a sign is held to; each field may be left out (decision D29's defaults).",
                            "properties": {
                                "refuted": { "type": "integer", "minimum": 0, "maximum": 100000, "description": "A ! losing more centipawns than this is refuted (default 150)." },
                                "questioned": { "type": "integer", "minimum": 0, "maximum": 100000, "description": "A ? losing fewer centipawns than this is questioned (default 30)." },
                                "bands": { "type": "array", "items": { "type": "integer", "minimum": 0, "maximum": 100000 }, "minItems": 3, "maxItems": 3, "description": "The evaluation bands' edges in centipawns, ascending: equal, slightly, clearly better, winning (default [30, 70, 150])." },
                                "min_depth": { "type": "integer", "minimum": 0, "maximum": 999, "description": "Shallower evaluations judge nothing (default 18)." },
                            },
                            "additionalProperties": false,
                        }));
                        o.insert("format".into(), json!({ "type": "string", "enum": ["csv", "markdown"], "description": "With out: csv (default) or markdown (a table under a title)." }));
                        o.insert("out".into(), json!({ "type": "string", "description": "Also write the list to this file." }));
                        o.insert("overwrite".into(), json!({ "type": "boolean", "description": "Write out even when it is the file of an open document or a file this call reads (default false: refused)." }));
                        o.insert("bom".into(), json!({ "type": "boolean", "description": "CSV to out: start the file with a UTF-8 byte order mark (default false)." }));
                        o.insert("title".into(), json!({ "type": "string", "maxLength": 200, "description": "Markdown: the title (default: the document's name)." }));
                        o.insert("lang".into(), json!({ "type": "string", "maxLength": 16, "description": "The piece letters' language as a BCP 47 tag (en, de, fr, es, pt, it, nl, ru, …). Default: chosen from the pages." }));
                        o.insert("ocr".into(), json!({ "type": "string", "enum": ["auto", "off", "all"], "description": "Chess OCR of the page image instead of the text layer, as chess_document: auto (default), off (a born-digital book) or all (a scanned book)." }));
                        o.insert("cipher_in".into(), json!({ "type": "string", "description": "A book cipher saved by an earlier run (cipher_out of chess_document), to start chess OCR from." }));
                        o.insert("reference_pgn".into(), json!({ "type": "string", "description": "The book's own PGN, at most 32 MiB and 4,096 games (relative to --root when set; without it, the one kept for doc, see reference): a move it plays is judged where it plays it." }));
                        insert_kept_reference(o);
                    }
                    insert_cache(&mut props);
                    insert_corrections(&mut props);
                    props
                },
                &["doc"],
            )),
        t("chess_review_pack_export", "Export a book's review to another machine", "Chess ▸ the review of doc in one file, out (confined to --root; plan A9-G5b): the diagram corrections, the decisions made on the book's PGN and the games kept for it, read from store, reference_store and games_store (the app's own by default), each part in its kind's own format; never the PGN's text, the path or a hash of it, nor the running PdfCraft's name; the document's name only with include_name. The book is named by its identifier, size and pages. Follows the document's security: nothing for one that does not allow copying, an encrypted one's only with allow_encrypted. Returns written, pack_id (a hash of what it holds: the same review gives the same pack), bytes, and the corrections, decisions, games and trash items it holds. The games' comments may hold the book's text (a capture): the pack is for one's own use.")
            .with(schema(
                json!({
                    "doc": doc(),
                    "out": { "type": "string", "description": "The pack file to write (relative to --root when set)." },
                    "include_name": { "type": "boolean", "description": "Name the document in the pack (default false)." },
                    "store": { "type": "string", "description": "The corrections folder (default as chess_correction_list's)." },
                    "reference_store": { "type": "string", "description": "The folder of the books' PGNs (default as chess_reference_status's)." },
                    "games_store": { "type": "string", "description": "The folder of the documents' games (default as chess_games's)." },
                    "allow_encrypted": { "type": "boolean", "description": "Export an encrypted document's review, which the pack keeps unencrypted (default false: refused)." },
                }),
                &["doc", "out"],
            )),
        t("chess_review_pack_import", "Import a book's review from another machine", "Chess ▸ a review pack (chess_review_pack_export; path, confined to --root, at most its cap) merged into doc's stores (store, reference_store, games_store; the app's own by default), plan A9-G5b. The whole pack is read and checked first, each part by its kind's rules: an entry that can't be read (a correction past the last page a document can have) is left out and counted as discarded, the rest imported; then one change per kind merges it by that kind's rule (corrections by uid and revision, decisions by move, games by uid and revision, the trash joined), so importing the same pack twice changes nothing. A pack of another book (another identifier, or another size and page count) is refused unless force is true; the games of a document a running PdfCraft autosaves are merged into only with merge true. Follows the document's security as the export does. Returns pack_id, other_book, imported (corrections, decisions, games, trash), discarded (corrections, decisions, games) and unmatched: corrections_orphan (corrections whose page the document does not have now: kept, applied to no diagram) and decisions_without_pgn (decisions not imported, the document keeping no book's PGN to apply them to).")
            .with(schema(
                json!({
                    "doc": doc(),
                    "path": { "type": "string", "description": "The pack file to read (relative to --root when set)." },
                    "force": { "type": "boolean", "description": "Import a pack of another book (default false: refused)." },
                    "merge": { "type": "boolean", "description": "Merge into the games a running PdfCraft autosaves for the document (default false: refused)." },
                    "store": { "type": "string", "description": "The corrections folder (default as chess_correction_list's)." },
                    "reference_store": { "type": "string", "description": "The folder of the books' PGNs (default as chess_reference_status's)." },
                    "games_store": { "type": "string", "description": "The folder of the documents' games (default as chess_games's)." },
                    "allow_encrypted": { "type": "boolean", "description": "Import into an encrypted document's stores, which keep it unencrypted (default false: refused)." },
                }),
                &["doc", "path"],
            )),
        t("chess_store_migrate", "Bring in the chess stores an earlier build kept elsewhere", "Chess ▸ the diagram corrections, the books' PGNs and the documents' games kept in from (a folder, confined to --root: a .pdfcraft folder with chess-corrections, chess-reference and chess-games, the app's chess or recovery chess folder with corrections, reference and games, or a folder of their files, the app's <id>.games files of before plan A9-G3b among them) merged into the stores the tools use (store, reference_store and games_store; by default the app's own, where the app keeps them since plans A9-G5a and A9-G3b). Each file is merged by its kind's rule into the file there that records the same document (corrections by uid and revision, a deletion staying deleted; the book's PGN kept or removed the later winning, with the choices of both; games by uid and revision, the trash joined), never copied over. from is only read: nothing in it is moved, changed or deleted, so a build that still writes there keeps working, and running this again merges only the files changed since (migrated.json in each store records each file's size and time when merged, and a hash of its folder and name, never its path). A file of a newer version or one that cannot be read is left where it is and counted. Returns, for corrections, reference and games: to (the store), merged (files merged the first time), changed (merged again, changed since), unchanged, newer, unreadable, left_here (files in the store that could not be merged into) and skipped (entries that could not be read). The app merges its own earlier folder (the recovery folder's chess) by itself when it starts, and the tools do the same the first time they use the app's folder.")
            .with(schema(
                json!({
                    "from": { "type": "string", "description": "The folder whose stores to bring in (relative to --root when set)." },
                    "store": { "type": "string", "description": "The corrections folder to merge into (relative to --root when set; default as chess_correction_list's)." },
                    "reference_store": { "type": "string", "description": "The folder of the books' PGNs to merge into (relative to --root when set; default as chess_reference_status's)." },
                    "games_store": { "type": "string", "description": "The folder of the documents' games to merge into (relative to --root when set; default as chess_games's)." },
                }),
                &["from"],
            )),
        t("chess_cache_status", "Show the books' readings kept on disk", "Chess ▸ the books' readings kept on disk (plan A9-N5): what scanning and chess OCR read of each page, kept so that a page read once is not read again when its document is opened again. The folder cache (the app's own by default, chess/reading in its data folder, as the app keeps them; confined to --root, and with --root or the automation roots outside them the reply says outside_root), or only doc's. Returns cache, books (folder, name: the document's file name, id0, pages, entries: page readings kept, set_aside: entries that did not check out, left beside them, bytes, used: its last use, seconds since 1970; most recently used first), entries, set_aside, bytes and max_bytes (512 MiB: past it the books used longest ago leave first). Nothing is changed: read access is enough, and a folder that is not there keeps none.")
            .ro()
            .with(schema(json!({ "doc": doc(), "cache": { "type": "string", "description": "A file path to the readings' folder (relative to --root when set). Default: the app's own." } }), &[])),
        t("chess_cache_clear", "Clear the books' readings kept on disk", "Chess ▸ take out the books' readings kept on disk (plan A9-N5): every book's, or only doc's, in the folder cache (the app's own by default; confined to --root, and refused when the app's folder is outside the folders the tools are confined to: give cache). Only the files the store makes are removed (each book's record, its page readings and those set aside), and a book's folder once nothing else is in it; anything else in the folder stays. The pages are read again the next time. Returns cache, books, files and bytes removed.")
            .destructive()
            .with(schema(json!({ "doc": doc(), "cache": { "type": "string", "description": "A file path to the readings' folder (relative to --root when set). Default: the app's own." } }), &[])),
        t("chess_library_build", "Build the Library of books", "Chess ▸ Library, without the interface (plan A9-N15a; the app's Library panel is still to come): walk the folders dirs (confined to --root) and index every book there whose index is not current, one at a time, at most max_books of them a call (each call goes on where the last stopped: a book whose index is current is not read again and does not count). The walk takes the PDFs by the folder's listing alone, in the order of their names: a symbolic link, a junction or a mount point is never followed (walk.links), a PDF or a folder whose data is in the cloud (a OneDrive file not downloaded: offline, recall on open or on data access) is never opened or listed (state cloud; walk.cloud_folders), and it stops at 16 levels of folders, 100,000 entries and 2,000 books, each cap said in walk.capped. The same content under two names is one book with both paths. The catalog keeps the folders of earlier builds and their books: a build of one folder forgets no other's, a book of the folders walked that the walk did not find is dropped (when the walk reached no cap), and the indexes no book of the catalog names any more (a book gone, or changed and read again under its new hash) are taken out, said in orphans. Just before a book is opened its entry is looked at again: a link now, in the cloud now, no longer a file, or over 1 GiB, it is not opened (reason link, in_cloud, gone, too_large). Each book is read as the Text tab reads it: the scan on workers cores (1 to 4; default the cores less one, at most 4), the pages read kept as they are read (in the Library's pages folder, at most 128 MiB, taken out once the book's index is written), the app's own readings (chess/reading) looked in and never changed, the corrections and the PGN kept for it in the app's stores, chess OCR where the text needs it, and the models of models_dir (else the folder the tools find). A book's index (<hash>.lib, at most 128 MiB for all) holds every diagram with a position and every position after a move of the text or of the book's PGN: the book's key (placement and side to move), the page, the diagram's place or the move's address, the move as numbered and its SAN, its game, its material and its pawn marks; and the book's games (players, event, ECO) and exercises. It is made under a key naming the book's content, the reading's versions and settings, the models', the corrections' and the PGN's digests: a changed book, another model, a correction or another PGN reads the book again; an index that does not check out is set aside (<hash>.lib.bad) and made again, never served. What is not indexed is said: state skipped with reason never (the book does not allow copying), ask (encrypted: left out until the person says yes in the Library panel, decision D31), does_not_open, too_large (over 1 GiB), unreadable, failed, link, in_cloud, gone or index_unreadable (its index could not be read now, another program holding it: left as it is, neither read again nor set aside), with error; full (the Library is at its 128 MiB); no_piece_model (diagrams in pictures not read: read again when the model comes). Returns library, dirs, books (paths, hash, title, pages, size, modified, state: indexed, partial, pending, skipped, cloud or full, reason, error, counts: pages_read, diagrams, read, review, moves, pgn_moves, games, exercises, positions, capped, needs_ocr; no_piece_model, index_bytes, and run when the call looked at it: current, scanned, from_library, from_app, kept, set_aside, index_set_aside, seconds), read (books read now), left (pending or partial), cloud, pages (scanned, from_library, from_app), walk, bytes (the Library's files: indexes, those set aside and staging files, all counted toward the cap), orphans and orphan_bytes, listing_truncated (the folder held more files than are listed), max_bytes, workers and outside_root (the app's corrections, PGNs and readings outside the roots: not used). catalog.json in the Library keeps the folders and every book's state. One build at a time is expected: two builds of one Library at once are not locked against each other. No document is opened in the app or changed.")
            .with(schema(
                json!({
                    "dirs": { "type": "array", "minItems": 1, "maxItems": 64, "items": { "type": "string" }, "description": "The folders to walk (relative to --root when set)." },
                    "library": { "type": "string", "description": "A file path to the Library's folder (relative to --root when set). Default: the app's own, chess/library in its data folder; with --root or the automation roots it must be inside them, else reading finds none (outside_root) and building or clearing is refused: give library." },
                    "max_books": { "type": "integer", "minimum": 1, "description": "Read at most this many books in this call (default: all); call again to go on." },
                    "workers": { "type": "integer", "minimum": 1, "maximum": 4, "description": "Cores a book's scan runs on (default: the cores less one, at most 4)." },
                    "models_dir": { "type": "string", "description": "The folder of the chess models (relative to --root when set). Default: the folder the tools find ($PDFCRAFT_MODELS, then models beside the executable)." },
                }),
                &["dirs"],
            )),
        t("chess_library_status", "Show the Library of books", "Chess ▸ Library, without the interface (plan A9-N15a): what the Library holds, from its catalog (written by chess_library_build) and its indexes, nothing read again: library, dirs, books (as chess_library_build lists them, and index: whether the book's index file is there), states (how many books are indexed, partial, pending, skipped, cloud, full), walk (what the last walk said: entries, capped, links, cloud_folders, unlisted), indexes, set_aside (indexes that did not check out, left beside them), staging (files of writes under way, or left by one that stopped), bytes (all of them), max_bytes, listing_truncated and updated (seconds since 1970). The Library is library (the app's own by default; confined to --root, and with --root or the automation roots outside it the reply says outside_root). Nothing is changed: read access is enough, and a folder that is not there holds none.")
            .ro()
            .with(schema(json!({ "library": { "type": "string", "description": "A file path to the Library's folder (relative to --root when set). Default: the app's own, chess/library in its data folder; with --root or the automation roots it must be inside them, else reading finds none (outside_root) and building or clearing is refused: give library." } }), &[])),
        t("chess_library_find", "Find in the Library of books", "Chess ▸ Library, without the interface (plan A9-N15b; the app's Library panel is still to come): look through every book the Library indexed (chess_library_build), never reading a page. What to look for, each part given holding: a position, fen (the start position without it, as chess_game takes it) and moves (SAN or UCI) played from there, as chess_position_find takes them, compared by its pieces and side to move (any_side: the pieces alone; a diagram whose side was assumed is compared by its pieces); san, the move that reached a position (Bxh7+: castling with letters or digits, annotation signs left out, a check or mate mark held to when given); player (White or Black), event and eco (the opening's code from its start: B9 finds B90), each a part of the text in any case; material and pawns as chess_pattern_find takes them (either_side, pawns.doubled, isolated, passed, side). Asked for a position, a move or a pattern, it lists positions; asked only for a player, an event or an opening, the games. Each indexed book's index is read once, one at a time; at most max are listed (100 by default, at most 1,000), all are counted. Returns library, fen (the position looked for), asked (positions or games), books (each with something found, in the catalog's order: hash, title, paths, total, found: page from 1, page_label as the book numbers it, diagram (from 1) or move (as numbered, 3.Bb5, with block and inline) or pgn (game and node of the book's PGN), san, game (from 1), side_assumed, main_line; games: game, pgn (of the book's PGN), white, black, event, date, eco, page, moves; games_total), total, listed, indexes_read, unread (indexes that were not there or did not check out, by hash and why: never served), not_indexed (books of the catalog not indexed, not looked in) and nothing (no index read, with why: not the same as nothing found). The Library is library (the app's own by default; with --root or the automation roots outside it the reply says outside_root). Nothing is changed.")
            .ro()
            .with(schema(
                json!({
                    "library": { "type": "string", "description": "A file path to the Library's folder (relative to --root when set). Default: the app's own, chess/library in its data folder; with --root or the automation roots it must be inside them, else reading finds none (outside_root) and building or clearing is refused: give library." },
                    "fen": { "type": "string", "description": "The position (default: the start position, when moves are given)." },
                    "moves": { "type": "array", "items": { "type": "string" }, "maxItems": 2000, "description": "Moves in SAN or UCI played from fen." },
                    "any_side": { "type": "boolean", "description": "Compare the pieces alone, either side to move (default false)." },
                    "san": { "type": "string", "maxLength": 120, "description": "A move by its SAN: every position it reached." },
                    "player": { "type": "string", "maxLength": 120, "description": "Part of a player's name (White or Black)." },
                    "event": { "type": "string", "maxLength": 120, "description": "Part of the event's name." },
                    "eco": { "type": "string", "maxLength": 120, "description": "The opening's code, from its start (B9 finds B90)." },
                    "material": { "type": "string", "description": "A material signature, White's pieces then Black's, each in the order K Q R B N P: KRP-KR." },
                    "either_side": { "type": "boolean", "description": "The material with the colours swapped matches too." },
                    "pawns": { "type": "object", "properties": { "doubled": { "type": "boolean" }, "isolated": { "type": "boolean" }, "passed": { "type": "boolean" }, "side": { "type": "string", "enum": ["white", "black", "either"] } } },
                    "max": { "type": "integer", "minimum": 1, "maximum": 1000, "description": "Most listed (default 100)." },
                }),
                &[],
            )),
        t("chess_library_clear", "Clear the Library of books", "Chess ▸ Library, without the interface (plan A9-N15a): take out the Library's indexes, every one with its catalog and the pages in progress, or only book's (its hash, or the path of a book the Library read: its index goes and the catalog says it is pending, so the next build reads it again). Only the files the Library makes are removed (catalog.json, <hash>.lib, those set aside, the pages in progress), and its folders once nothing else is in them; anything else in the folder stays. The books themselves are never touched. Returns library, book, indexes, files and bytes removed, catalog_error (the catalog could not be written again after one book was cleared, and why) and listing_truncated (the folder held more files than are listed: those past them stay).")
            .destructive()
            .with(schema(json!({ "library": { "type": "string", "description": "A file path to the Library's folder (relative to --root when set). Default: the app's own, chess/library in its data folder; with --root or the automation roots it must be inside them, else reading finds none (outside_root) and building or clearing is refused: give library." }, "book": { "type": "string", "description": "A book's hash (64 hexadecimal digits), or the path of a book the Library read (relative to --root when set). Default: everything." } }), &[])),
        t("chess_reference_decide", "Choose on a move in conflict with the book's PGN", "Chess ▸ Text ▸ Use the PGN's move / Keep the book's move / Undo the choice, without the interface: keep or undo a choice for one move in conflict with the PGN kept for doc, in the folder store (the app's own by default, as the app keeps them; confined to --root), in place of one made on it before. The move is named by page (from 1), block and inline as chess_conflicts gives them; the pages are read again as it reads them, so pass the same pages, lang and ocr, and a place with no move in conflict is refused. choice: book (the book's move stands: the PGN is the one wrong, and chess_errata leaves the row out) or pgn (the PGN's move is the one to follow), or none to undo the choice made: the move is to review again, and an earlier build's copy does not bring the choice back (with no choice there, nothing is written). Neither the document nor the game read changes. Refused when no PGN is kept, for a document that does not allow copying, for an encrypted one unless allow_encrypted, and for a store file of a newer version. Returns page, block, inline, printed, pgn_move, choice (null once undone), undone (whether there was a choice to undo), decisions (how many are kept) and file.")
            .with(schema(
                {
                    let mut props = chess_props(true);
                    if let Some(o) = props.as_object_mut() {
                        o.insert("page".into(), json!({ "type": "integer", "minimum": 1, "description": "The move's page, from 1." }));
                        o.insert("block".into(), json!({ "type": "integer", "minimum": 0, "description": "The move's block on the page, as chess_conflicts gives it." }));
                        o.insert("inline".into(), json!({ "type": "integer", "minimum": 0, "description": "The move's place in the block, as chess_conflicts gives it." }));
                        o.insert("choice".into(), json!({ "type": "string", "enum": ["book", "pgn", "none"], "description": "book: keep the book's move; pgn: use the PGN's; none: undo the choice made." }));
                        o.insert("reference_store".into(), json!({ "type": "string", "description": "The folder of the books' PGNs (default as chess_reference_status's)." }));
                        insert_text_reading(o);
                    }
                    insert_cache(&mut props);
                    // After the cache's, which says it for the readings alone.
                    if let Some(o) = props.as_object_mut() {
                        o.insert("allow_encrypted".into(), json!({ "type": "boolean", "description": "Keep the choice, and with cache the pages' readings, for an encrypted document, unencrypted (default false: refused). Never for a document that does not allow copying." }));
                    }
                    insert_corrections(&mut props);
                    props
                },
                &["doc", "page", "block", "inline", "choice"],
            )),
        t("chess_reference_clear", "Remove the book's PGN kept for a document", "Chess ▸ Remove the book's PGN, without the interface: remove the copy of the book's PGN kept for doc in the folder store (the app's own by default, as the app keeps them; confined to --root): its file stays, saying when the PGN was removed, so an earlier build's copy, older, does not bring it back. Refused for a file of a newer version, which is left as it is. Returns cleared: whether one was kept. The document is not changed.")
            .destructive()
            .with(schema(json!({ "doc": doc(), "reference_store": { "type": "string", "description": "A file path to the folder of the books' PGNs, one file per document (relative to --root when set). Default: the app's own folder of the books' PGNs (chess/reference in its data folder, where the app keeps them); with --root or the automation roots it must be inside them, else reading finds none (outside_root) and changing is refused: give reference_store." }, }), &["doc"])),
        t("chess_games", "Edit a collection of chess games", "Chess ▸ Board ▸ Games in this document, without the interface: start from a collection of games in PGN, inline in pgn or read from the .pgn file path (a byte order mark dropped, each line that is not UTF-8 read as Windows-1252; not both; one blank game without either; at most 256 games and 32 MiB, split at the tag line that follows moves; a game that cannot be read at all is refused, never left out), game active shown (0-based, the first by default), and apply ops in order, as the app's list does: list (the games); set_active {game}; rename {game?, white?, black?, event?, site?, date?, round?} (sets those tags, so the name is in the PGN; an empty value removes the tag; the others are kept; date is YYYY.MM.DD with ? for each unknown digit, any other is refused); duplicate {game?} (a copy right after it, shown); delete {game?} (the game shown stays shown; deleting it shows the one after it, the one before at the end; deleting the last game leaves a blank one); move {game?, to} (to its place once moved, any place; the game shown stays shown); new_from {game?, at?} (a game starting at the position of move at of that game, an address as in chess_pgn_edit, the main line's last move by default, with SetUp/FEN tags, right after it and shown); new_at {game?, fen} (a game starting at position fen, as the board's Set up a position makes one over a game with moves: right after game, which keeps its moves, and shown); export {game?} (that game's PGN, or the whole collection's). game is 0-based and defaults to the game shown. Each op adds a report entry with ok and active (the game shown after it); a refused op adds ok: false with the error, changes nothing and stops the list. Returns encoding (how path was read: utf-8, utf-8 with BOM, windows-1252 or mixed; null for pgn), games (index, name: White–Black, else the player, else the event, or null; white, black, event, site, date, round, moves counted as a scoresheet does, start_fen, shown, pgn_stopped: the first move of its PGN that could not be played, and pgn_stop_reason: why, illegal, ambiguous, too_long or too_deep), active, count, pgn (every game in list order, a blank line between two), report, applied, and written: the file out the collection was written to (atomically; only when every op was applied; relative to the root when files are confined), else null. A game read only up to a move that could not be played (pgn_stopped) would be written with the rest of that line as a comment where it stopped (text, no longer moves): out is then refused unless allow_truncate is true. out may be path, but not the file of an open document unless overwrite is true. With doc, the collection starts from the games the app keeps for that open document (in games_store, by default the app's data folder, where the app autosaves them since plan A9-G3b), and the games of pgn or path, when given, are added after them (an import; at most 256 games in all); once every op was applied the list is kept there again (unless keep is false, or an op was refused), merged game by game with what the store has then, by uid and revision, so games another writer added are never lost: a game the ops changed takes a higher revision, one they deleted is kept as deleted. A document whose games a running PdfCraft autosaves is refused unless merge is true; an encrypted one unless allow_encrypted is true, and one that does not allow copying always. Returns store (null without doc): folder, file, kept, games (the document's games now), theirs (games the store had that were not in the list: added or changed by another writer since), unlisted (stored games the list cannot show, a position that cannot be played or a PGN it cannot read, kept as they are), outside_root, and what the store could not read or set aside.")
            .with(schema(
                json!({
                    "pgn": { "type": "string", "maxLength": 33554432, "description": "The games in PGN. Not with path. With doc: games added after the document's." },
                    "path": { "type": "string", "description": "A file path to a .pgn file to read the games from (relative to --root when set). Not with pgn. With doc: games added after the document's." },
                    "doc": { "type": "integer", "minimum": 1, "description": "An open document: start from the games kept for it, and keep the list for it again (plan A9-G3b)." },
                    "games_store": { "type": "string", "description": "With doc: the folder of the documents' games (relative to --root when set; default: the app's data folder)." },
                    "keep": { "type": "boolean", "description": "With doc: keep the list for the document once every op was applied (default true; false only reads)." },
                    "merge": { "type": "boolean", "description": "With doc: merge into the games a running PdfCraft autosaves for the document (default false: refused)." },
                    "allow_encrypted": { "type": "boolean", "description": "With doc: keep the games of an encrypted document, which the store keeps unencrypted (default false: refused)." },
                    "active": { "type": "integer", "minimum": 0, "maximum": 255, "description": "The game shown at the start (0-based; default 0)." },
                    "out": { "type": "string", "description": "A file path to write the collection to as PGN, in list order, once every op was applied (relative to --root when set; it may be path). Omit to only return it." },
                    "allow_truncate": { "type": "boolean", "description": "Write out even when a game was read only up to a move that could not be played (pgn_stopped), cut there (default false: refused, so nothing after that move is lost unasked)." },
                    "overwrite": { "type": "boolean", "description": "Write out even when it is the file of an open document (default false: refused)." },
                    "ops": {
                        "type": "array",
                        "maxItems": crate::chess_games::MAX_OPS,
                        "description": "The operations, applied in order.",
                        "items": {
                            "type": "object",
                            "properties": {
                                "op": { "type": "string", "enum": ["list", "set_active", "rename", "duplicate", "delete", "move", "new_from", "new_at", "export"] },
                                "game": { "type": "integer", "minimum": 0, "maximum": 255, "description": "The game acted on (0-based). Default: the game shown (export: every game)." },
                                "to": { "type": "integer", "minimum": 0, "maximum": 255, "description": "move: the game's place once moved (0-based)." },
                                "at": { "type": "string", "maxLength": 65536, "description": "new_from: main:<half-move> or path:<i.j.k> in the game (default: its main line's last move)." },
                                "fen": { "type": "string", "maxLength": 256, "description": "new_at: the position the new game starts at." },
                                "white": { "type": "string", "maxLength": 1024, "description": "rename: the White tag (empty removes it)." },
                                "black": { "type": "string", "maxLength": 1024, "description": "rename: the Black tag (empty removes it)." },
                                "event": { "type": "string", "maxLength": 1024, "description": "rename: the Event tag (empty removes it)." },
                            },
                            "required": ["op"],
                        },
                    },
                }),
                &[],
            )),
        t("chess_games_book", "Export chess games as a book", "Chess ▸ Board ▸ Games in this document ▸ Export as book, without the interface (plan A9-N9): games of a PGN (inline in pgn or the .pgn file path, read as chess_games reads them; at most 256 games and 32 MiB), those listed in games (0-based, in the order given; default all), written to out as a book by the writers of Chess ▸ Export (format html, epub, docx, rtf or markdown, as chess_export_html and the others write a book read from a PDF): a page per game with a heading (its players, else its event, else Game n), a line of its event, site, date and round, a diagram of its start position when it has one of its own (SetUp/FEN), and its moves in paragraphs, the main line in bold and the variations of a main-line move in a paragraph of their own between brackets, comments and annotation glyphs where they are, the result at the end, and a diagram of the position after each move marked $220 ($221: from Black's side). Diagrams, figurines, pieces, links, board_theme, diagram_px and the user's fonts as the chess exports take them; lang is the language of the book's text (BCP 47, default English); title defaults to out's file name. Markdown's images go in a folder beside out, as chess_export_markdown's. An EPUB's identifier is made from the games' PGN (the same games make the same book) and it has no cover. PGN is refused: the games are their own PGN (chess_games). out (and Markdown's folder) is confined to --root, and may not be path or an open document's file unless overwrite. Returns out, bytes, format, games, diagrams, diagrams_drawn, moves, image_dir, encoding, pgn_stopped (games read only up to a move that could not be played, written up to there with the rest as a comment), text_font, sign_font, pieces and notes. epubcheck is not run.")
            .with(schema(
                json!({
                    "pgn": { "type": "string", "maxLength": 33554432, "description": "The games in PGN. Not with path." },
                    "path": { "type": "string", "description": "A file path to a .pgn file to read the games from (relative to --root when set). Not with pgn." },
                    "games": { "type": "array", "items": { "type": "integer", "minimum": 0, "maximum": 255 }, "maxItems": 256, "description": "The games to write (0-based, each once, in the order given). Default: all." },
                    "format": { "type": "string", "enum": ["html", "epub", "docx", "rtf", "markdown"], "description": "The book's format." },
                    "out": { "type": "string", "description": "The file to write (relative to --root when set)." },
                    "overwrite": { "type": "boolean", "description": "Write out even when it is path or the file of an open document (default false: refused)." },
                    "title": { "type": "string", "maxLength": 200, "description": "The book's title (default: out's file name)." },
                    "lang": { "type": "string", "maxLength": 35, "description": "The language of the book's text, a BCP 47 tag (en, pt-BR, …; default: English)." },
                    "diagrams": { "type": "string", "enum": ["svg", "fen"], "description": "Diagrams as drawn boards (default) or as FEN text." },
                    "figurines": { "type": "string", "enum": ["unicode", "letters", "printed"], "description": "Pieces in moves as Unicode figurines (default), letters, or as written in the PGN (English letters)." },
                    "letters_lang": { "type": "string", "maxLength": 16, "description": "With figurines: letters, the language of the letters (default en)." },
                    "links": { "type": "boolean", "description": "A lichess link under each diagram (default true)." },
                    "link_text": { "type": "string", "maxLength": 80, "description": "The links' text (default \"Analyze on lichess\")." },
                    "pieces": { "type": "string", "enum": pieces_values(), "description": "installed (default), geometric, or a set PdfCraft ships, by id, as the chess exports take it." },
                    "board_theme": board_theme(),
                    "diagram_px": { "type": "integer", "minimum": 32, "maximum": 2400, "description": "Word, RTF and Markdown: the diagram images' side in pixels. Left out, each format's own: 900 for RTF and Markdown, 432 for Word (the fallback of its SVG)." },
                    "review_marks": { "type": "boolean", "description": "HTML and EPUB: highlight what is to review (games played have nothing; default as the exports)." },
                }),
                &["format", "out"],
            )),
        t("content_draw", "Draw content operators", "Draw a fragment of PDF content-stream operators (ISO 32000-2 §8–9) on top of a page, in its default user space (points, y up, origin at the media box's corner; /Rotate is not applied), as page content of its own wrapped in q … Q. Checked first and refused with the reason: at most 4 MiB; q/Q, BT/ET and marked content balanced (q at most 28 deep); operand counts and finite numbers; only path, clipping, device colour (g, rg, k, and cs/CS with DeviceGray, DeviceRGB or DeviceCMYK), general graphics state, text and marked-content operators with inline property lists; nothing that needs a page resource (Do, gs, sh, inline images, patterns). Text may use /PCHelv, /PCTimes or /PCCour (standard fonts, WinAnsi), which are added for it. One undo step.")
            .with(schema(
                json!({
                    "doc": doc(),
                    "page": { "type": "integer", "minimum": 1 },
                    "ops": { "type": "string", "maxLength": 4194304, "description": "The operators, e.g. \"1 0 0 rg 72 72 144 72 re f\"." },
                }),
                &["doc", "page", "ops"],
            )),
        t("chess_replace_diagram", "Replace a chess diagram", "Chess ▸ Replace diagram: draw a new board, as vector paths, over diagram index of page (numbered as chess_detect numbers them, with the same scan settings; generation is the one chess_detect reported, and a document changed since is refused). The board shows upright as the page is displayed, as large as fits in the diagram's box and centred. The old diagram: an embedded image that is the diagram is deleted; text in a chess diagram font is removed and its box covered; anything else (a scanned page, squares drawn as paths, an image that also holds a caption) is covered with opaque white and stays in the page's content underneath. With neither fen nor placement, the position kept for the diagram in the corrections folder store is drawn (Redraw in the PDF; from_correction gives its uid), and keep_correction keeps the position drawn as the diagram's correction with the page as it is after the drawing (correction: uid, kind, rev, file), so the correction follows the page. Returns what was done (old_diagram: image_deleted, text_removed_and_covered or covered), the diagram's box, the cover and the board's box (user space; rect and board_rect from the top-left of the displayed page), the piece set used, and notes on what stays. One undo step; dry_run changes nothing. Needs permission to change the document.")
            .destructive()
            .with(schema(chess_replace_props(), &["doc", "page", "index", "generation"])),
        t("doc_export_all_images", "Export all images", "Write the images that pages use into a folder (`<name>_Page_<n>_Image_<k>.jpg|png`, n zero-padded to the page count's digits and k to the image count's), each once: JPEG images unchanged, others as PNG with their soft mask as alpha. min_size skips images with fewer pixels on their shorter side. Images that can't be decoded yet (JPEG 2000, separations), or past what one export may decode or hold, are listed under skipped, with the reason. Includes unsaved edits.")
            .cmd("export.all_images")
            .with(schema(
                json!({
                    "doc": doc(),
                    "folder": { "type": "string" },
                    "pages": pages("whose images to export (default: all)"),
                    "min_size": { "type": "integer", "minimum": 0, "description": "Skip images smaller than this many pixels on their shorter side (default 0)." },
                }),
                &["doc", "folder"],
            )),
        t("doc_export_text", "Export text", "Write the reading-order text of pages to a .txt file (pages separated by form feeds).")
            .cmd("export.text")
            .with(schema(json!({ "doc": doc(), "path": { "type": "string" }, "pages": pages("to export (default: all)") }), &["doc", "path"])),
        t(
            "fill_sign_add",
            "Fill & Sign: type text or place a mark",
            "Fill in a form that has no fields, as Acrobat's Fill & Sign does: type text (`text`, default 10 pt; `font_size` 4–300 pt; optional `color` as #RRGGBB for text/date, default black; `border` 0–12 pt around it, default none, in its colour or `border_color`), place a check, cross, dot or line, today's date (in Preferences ▸ Date format, see fill_sign_date_format, or `format`; `font_size` also applies), or a signature or initials (either `text` drawn in a script font, or `path` to a local PNG/JPEG image up to 4 MiB and 32 megapixels, scaled down to 4 megapixels, preserving transparency; with `scan: true`, `path` is instead a photo of a signature on paper, within the same limits: the signature is found, and the paper, shadows and table around it are removed, with `sensitivity` 0–100, default 50, picking up fainter ink when higher). `at` [x, y] is in points from the top-left of the page: text's top-left, mark's centre, signature's left edge centred vertically. Image signatures fit within 150 pt wide and 32 pt tall (24 pt for initials). Creates movable, undoable annotations. Typed Thai is drawn from PdfCraft's built-in Thai face (a build without one refuses it); other typed text the standard fonts can't draw is saved and drawn as `?` (`warnings` in the result says so); a typed signature neither the script font nor its fallback can draw is refused (pass `path` instead).",
        )
        .cmd("sign.fill.text")
        .with(schema(
            json!({
                "doc": doc(),
                "page": { "type": "integer", "minimum": 1 },
                "type": { "type": "string", "enum": ["text", "check", "cross", "dot", "line", "date", "signature", "initials"] },
                "at": point(),
                "text": { "type": "string", "minLength": 1 },
                "font_size": { "type": "number", "minimum": 4, "maximum": 300, "description": "For type text or date (default 10 pt)." },
                "color": color(),
                "border": { "type": "number", "minimum": 0, "maximum": 12, "description": "For type text or date: a border around it in points, in the text's colour (default 0, none)." },
                "border_color": { "type": "string", "description": "With border: its own colour, #RRGGBB or a colour name." },
                "border_shape": { "type": "string", "enum": ["rectangle", "oval", "circle"], "description": "With border, for type text or date: the border's shape (default rectangle); an oval or a circle goes around the text." },
                "path": { "type": "string", "description": "PNG or JPEG for signature/initials; pass either path or text." },
                "scan": { "type": "boolean", "description": "With path: scan a photo of a signature on paper (default false)." },
                "sensitivity": { "type": "integer", "minimum": 0, "maximum": 100, "description": "With scan: how faint ink may be, 0–100 (default 50)." },
                "format": { "type": "string", "description": "For type date: this pattern instead of the date-format preference, e.g. \"dd.mm.yyyy\"." },
                "language": { "type": "string", "description": "For type date: month and weekday names in this language code (see fill_sign_date_format) instead of the preference." },
                "author": { "type": "string" },
            }),
            &["doc", "page", "type", "at"],
        )),
        t("fill_sign_date_format", "Date format for Fill & Sign", "Preferences ▸ Date format: the pattern Fill & Sign dates use (default m/d/yyyy). Set it with `format` (Acrobat date codes yyyy yy mmmm mmm mm m dddd ddd dd d, other runs of y, m or d are refused; H h M s t are time letters and need \\ before them; \\ shows the next character as is), or read it. `language` sets the language of month and weekday names (a code from `languages`, or `auto` to follow the app's interface language; English headless). Returns the format, the language, today in them, `unwritable` (characters of today's date that Fill & Sign can't write into a PDF yet, Western European only; fill_sign_add refuses such a date), the ready-made presets and the languages.")
            .with(schema(json!({ "format": { "type": "string", "minLength": 1, "maxLength": 64 }, "language": { "type": "string" } }), &[])),
        t(
            "doc_create",
            "Create a PDF",
            "Create a new, unsaved document and return it like doc_open: `blank` (pages, width, height in points; default 1 US Letter page), `images` (paths of PNG, JPEG, TIFF (every page), GIF or BMP files, one page each at the image's resolution, or every image on a page of one size with page_size) or `text` (a .txt path, or `text` directly; set in Helvetica, or in the bundled Inter face when it has Latin, Greek or Cyrillic letters outside Western European (WinAnsi); other characters are refused). Save it with doc_save and a path.",
        )
        .with(schema(
            json!({
                "from": { "type": "string", "enum": ["blank", "images", "text"] },
                "paths": { "type": "array", "items": { "type": "string" }, "minItems": 1 },
                "dpi": { "type": "number", "minimum": 1, "maximum": 1200, "description": "For images: override the embedded resolution without resampling. 72 gives one point per pixel; omit to use each image's resolution (72 when absent)." },
                "text": { "type": "string" },
                "path": { "type": "string" },
                "pages": { "type": "integer", "minimum": 1, "maximum": 10000 },
                "width": { "type": "number", "minimum": 3 },
                "height": { "type": "number", "minimum": 3 },
                "name": { "type": "string", "description": "Name for the new document (default derived from the source)." },
                "page_size": { "type": ["string", "array"], "items": { "type": "number", "minimum": 3, "maximum": 14400 }, "minItems": 2, "maxItems": 2, "description": "For image files: put each image on a sheet of this size instead of a page as large as the image. A paper name (A4, Letter, Legal, Tabloid, A0-A6, ARCH A-E, ANSI C-E) or [width, height] in points, each between 3 and 14400 (the largest a PDF page may be); the image is scaled to fit and centred." },
                "page_turn": { "type": "boolean", "description": "With page_size: turn the sheet to match each image's orientation, so a landscape photo gets a landscape page (default true)." },

            }),
            &["from"],
        )),
        t("doc_reduce", "Reduce file size", "Write a smaller copy to `path`. With quality=screen (default), colour and grey images above 225 ppi are downsampled to 150 ppi at JPEG quality 60; black-and-white scans use the existing 300 ppi and CCITT Group 4 settings, or 1-bit Flate when smaller. With quality=print, supported unmasked JPEGs use quality 85 and are downsampled to 300 ppi above 450 ppi. Lossless graphics and masked images keep their samples and resolution in print mode. Both modes drop thumbnails, merge duplicate resources, drop unused objects and use compressed object streams. Images past the decode budget stay as they are and are counted in images_refused; streams only being converted from LZW to Flate remain LZW past the budget and are not counted. If the copy would not be smaller, nothing is written and written is false. A smaller copy that cannot be reopened with its pages is refused and nothing is written, as doc_save refuses one. The open document is unchanged.")
            .cmd("optimize.reduce")
            .with(schema(json!({ "doc": doc(), "path": { "type": "string" }, "quality": { "type": "string", "enum": ["screen", "print"] } }), &["doc", "path"])),
        t("doc_initial_view", "Initial view", "Read or change how the document opens (Document Properties ▸ Initial View) and its reading options: navigation (page, bookmarks, pages, attachments, layers), layout (default, single, continuous, two_up, two_up_continuous, two_up_cover, two_up_continuous_cover), magnification (default, actual, fit_page, fit_width, fit_height, fit_visible, or a percentage), page, window options (fit_window, center_window, full_screen, display_title), interface options (hide_menubar, hide_toolbar, hide_window_ui), language and binding (left, right). Only the given ones change; returns the result. Undoable.").with(schema(
            json!({
                "doc": doc(),
                "navigation": { "type": "string", "enum": ["page", "bookmarks", "pages", "attachments", "layers"] },
                "layout": { "type": "string", "enum": ["default", "single", "continuous", "two_up", "two_up_continuous", "two_up_cover", "two_up_continuous_cover"] },
                "magnification": {},
                "page": { "type": "integer", "minimum": 1 },
                "fit_window": { "type": "boolean" },
                "center_window": { "type": "boolean" },
                "full_screen": { "type": "boolean" },
                "display_title": { "type": "boolean" },
                "hide_menubar": { "type": "boolean" },
                "hide_toolbar": { "type": "boolean" },
                "hide_window_ui": { "type": "boolean" },
                "language": { "type": "string" },
                "binding": { "type": "string", "enum": ["left", "right"] },
            }),
            &["doc"],
        )),
        t("doc_audit_space", "Audit space usage", "How many bytes each kind of content takes and its share of the file (PDF Optimizer ▸ Audit space usage): images, content streams, fonts, forms, comments, structure, bookmarks, … and document overhead.")
            .ro()
            .cmd("optimize.advanced")
            .with(schema(json!({ "doc": doc() }), &["doc"])),
        t("text_lines", "List text lines", "The lines of existing text on a page (Edit a PDF ▸ Edit text): number, text, box (top-left-origin points), font and size. Use the number with text_edit.")
            .ro()
            .cmd("edit.edit_text")
            .with(schema(json!({ "doc": doc(), "page": { "type": "integer", "minimum": 1 } }), &["doc", "page"])),
        t("image_hit", "Hit test page artwork", "List image/Form numbers whose placement and all clipping paths contain point [x,y] in top-left-origin points. Bezier curves, even-odd/nonzero fill and holes are respected; a picture with transparency (soft mask, /Mask, stencil) counts only where it shows. Read only.")
            .ro()
            .cmd("edit.edit_text")
            .with(schema(json!({"doc":doc(),"page":{"type":"integer","minimum":1},"point":{"type":"array","items":{"type":"number"},"minItems":2,"maxItems":2}}), &["doc","page","point"])),
        t("page_images", "List page images", "The raster images and grouped Form artwork a page draws (Edit a PDF): number, full placement rect and visible_rect after page/path clipping (top-left-origin points; null if fully hidden), kind (image/form), pixel size ([0,0] for forms), resource name and opacity (the fill opacity, 0 to 1, the page's graphics states draw it at; soft masks and transparency groups around it are not counted). Forms include nested graphics and are edited as a whole. Numbers count forms and images together in drawing order, so a page with forms numbers its images differently than before forms were listed: always take numbers from a fresh page_images call.")
            .ro()
            .cmd("edit.edit_text")
            .with(schema(json!({ "doc": doc(), "page": { "type": "integer", "minimum": 1 } }), &["doc", "page"])),
        t("image_edit", "Edit an image", "Change one of a page's images (number from page_images): action move (rect: new full placement box in top-left-origin points, based on page_images.rect), crop (rect: the part to keep, top-left-origin points; the pixels stay in place and page_images.visible_rect shows the result; a later move carries the crop along), remove_crop (remove a crop created by PdfCraft while preserving clipping paths from the original document), rotate (quarters clockwise, default 1), rotate_by (degrees: any angle clockwise about the visible centre; the box in page_images then becomes the turned image's bounding box), transform (matrix: 6 numbers [a, b, c, d, e, f] in top-left-origin points, applied after the current placement so a point (x, y) of the image moves to (a·x + c·y + e, b·x + d·y + f); finite, with a·d − b·c not 0; the box in page_images becomes the transformed image's bounding box), flip_horizontal (reflect left/right on the displayed page), flip_vertical (reflect top/bottom on the displayed page; both flip actions follow the page rotation), replace (path: an image file, drawn in the same place), delete, opacity (opacity: 0 transparent to 1 opaque; Form artwork applies it to each thing it draws, so where a form without a transparency group overlaps its own shapes the overlap shows darker; setting it again replaces the value, setting the value already in effect is refused, and page_images.opacity reports it), ungroup (Form artwork only: its content is drawn in place, so its text becomes editable with text_paragraphs/text_edit and its pictures separate; refused for knockout groups and for transparency groups that blend inside, are drawn translucent or blend in a colour space other than the page's, which would composite differently, and for forms whose /DefaultGray, /DefaultRGB or /DefaultCMYK the page doesn't share, which would stop remapping their colours), or arrange: bring_to_front, send_to_back, bring_forward, send_backward (reorder stacking order among content on the page; errors when the image is already at the requested limit; arranging an added image converts it into an ordinary page image). Undoable. The selected image crop transforms with its pixels, isolating shared path scopes while retaining neighboring painting. Text-outline clips return a clear error. Rotation/flip use the visible centre. Form artwork supports move/resize/rotate/flip/delete as a group; replace and image_save only support raster images.")
            .cmd("edit.edit_text")
            .with(schema(
                json!({
                    "doc": doc(),
                    "page": { "type": "integer", "minimum": 1 },
                    "image": { "type": "integer", "minimum": 1 },
                    "action": { "type": "string", "enum": ["move", "crop", "rotate", "rotate_by", "transform", "flip_horizontal", "flip_vertical", "replace", "delete", "bring_to_front", "send_to_back", "bring_forward", "send_backward", "remove_crop", "ungroup", "opacity"] },
                    "opacity": { "type": "number", "minimum": 0, "maximum": 1 },
                    "rect": { "type": "array", "items": { "type": "number" }, "minItems": 4, "maxItems": 4 },
                    "quarters": { "type": "integer" },
                    "degrees": { "type": "number" },
                    "matrix": { "type": "array", "items": { "type": "number" }, "minItems": 6, "maxItems": 6 },
                    "path": { "type": "string" },
                }),
                &["doc", "page", "image", "action"],
            )),
        t("image_save", "Save image as", "Write one of a page's raster images (number from page_images; forms are refused) to path: JPEG images unchanged, others as PNG (the extension is added when missing).")
            .destructive()
            .cmd("edit.edit_text")
            .with(schema(json!({ "doc": doc(), "page": { "type": "integer", "minimum": 1 }, "image": { "type": "integer", "minimum": 1 }, "path": { "type": "string" } }), &["doc", "page", "image", "path"])),
        t("text_font_files", "List installed document fonts", "Discover openly licensed, embeddable TrueType/OpenType files on request. Optional directories (at most 16) restrict the scan; with --root, only that root is scanned by default and supplied folders must stay inside it. The scan skips symlinks, collections and invalid/licence-restricted fonts, with depth, entry and byte budgets. Select a returned path with text_font_import.")
            .ro().cmd("edit.edit_text")
            .with(schema(json!({"directories":{"type":"array","items":{"type":"string"},"maxItems":16}}), &[])),
        t("text_font_import", "Load document font", "Load an explicitly selected, openly licensed full TrueType/OpenType face into a page. The program's family, embedding permissions and licence declaration are validated. Completes source subsets of the same face without replacing existing glyphs. Returns a font resource usable with text_edit.font_resource. Undoable; respects root confinement. No system-interface fallback is exported.")
            .cmd("edit.edit_text")
            .with(schema(json!({"doc":doc(), "page":{"type":"integer","minimum":1}, "path":{"type":"string"}}), &["doc","page","path"])),
        t("text_fonts", "List document fonts", "List validated embedded source faces and approved full preview faces for a page. Full registered resources and bundled choices can be selected by text_edit.font_resource. builtin:thai explicitly replaces a paragraph or range with the bundled Noto Sans Thai; a build without that face never lists it and text_edit refuses it there (a page whose fonts fill the listing budget may also omit it, but text_edit still accepts it). preview_only faces cannot be selected.")
            .ro().cmd("edit.edit_text")
            .with(schema(json!({"doc":doc(), "page":{"type":"integer","minimum":1}}), &["doc","page"])),
        t("text_prepare", "Prepare grouped text", "Make existing text inside supported Form XObjects directly editable on one page. Replaces placements with their original operators and resources, preserving position, clipping and other pages. Refuses unsafe transparency, tags or malformed content. Adds no text or cover boxes. Returns prepared_groups (placements made editable), repaired_fonts (damaged legacy Thai maps repaired) and refused_groups ('name: reason' for each group left as it was). Also repairs the page's own damaged legacy Thai maps, grouped or not. Fails when the page has nothing to prepare or repair. Undoable; list text_paragraphs again afterwards.")
            .cmd("edit.edit_text")
            .with(schema(json!({"doc":doc(), "page":{"type":"integer","minimum":1}}), &["doc","page"])),
        t("text_paragraphs", "List paragraphs", "The paragraphs on a page (adjacent source runs grouped into aligned visual rows, including mixed fonts, sizes and colours): number, text, editor_text (visual rows separated by newlines), rows and source line numbers, box (top-left-origin points), font and size, and clipping: true for text drawn as a clipping path, which text_edit refuses. Use the number with text_edit's paragraph: until you list the page again, a number names the paragraph listed here, even after edits regroup the page.")
            .ro()
            .cmd("edit.edit_text")
            .with(schema(json!({ "doc": doc(), "page": { "type": "integer", "minimum": 1 } }), &["doc", "page"])),
        t("text_edit_layout", "Measure text draft", "Measure a paragraph draft using the same PDF rewrite as Apply, without changing the document. Returns source_rect, draft_rect (top-left-origin points), overflow, and the embedded sfnt source faces available to the inline editor. Text defaults to the unchanged paragraph. Optional size, width, font_resource and disjoint UTF-8 ranges preview formatting changes.")
            .ro()
            .cmd("edit.edit_text")
            .with(schema(json!({ "doc": doc(), "page": { "type": "integer", "minimum": 1 }, "paragraph": { "type": "integer", "minimum": 1 }, "text": { "type": "string" }, "size": { "type": "number" }, "width": { "type": "number" }, "font_resource":{"type":"string"}, "ranges":{"type":"array","maxItems":1024,"items":{"type":"object"}} }), &["doc", "page", "paragraph"])),
        t("text_edit", "Edit text", "Replace the text of one paragraph (paragraph, from text_paragraphs: rewrapped to the paragraph's width with its line spacing) or one line (line, from text_lines) in place, keeping position, size and colour. For a mixed-style region, editor_text supplies visual row breaks; surviving text keeps its source-run styles and inserted text inherits the surrounding run. For a paragraph, also change its formatting: font (helvetica, times, courier) with bold/italic, size (points), color (#rrggbb), align (left, center, right, justify), underline, line_spacing (× size), char_spacing (points) and scale (horizontal, percent), or move it (dx, dy in points; up is +dy) and rewrap it to a new width (points); text may then be omitted. Its own font is reused when it can show every character and no font/weight change is requested; otherwise it uses a standard font matching the source style or, for text no standard font can show, real fallback outlines from PdfCraft's own faces, from the one that has every character: the craft-fonts Japanese faces (Mincho/Gothic matching the requested/source family and available weight) or, behind them, the bundled Inter face, which carries the Latin, Greek and Cyrillic letters they lack (Uzbek қ, Kazakh ә). The result shows the font used, and for a paragraph its text unless the document's security doesn't allow copying. For a line it shows the line's font and its index on the page as it is now, and the line's text only when it reads back as the typed text and the document's security allows copying. When an empty or whitespace-only edit removes the line, the result has no line field. Missing Japanese weights use Regular, not synthetic bold; the small web build has only Gothic Regular. Paragraph bold may be set without font to keep the source family. Text that no available font can show is refused. A paragraph number is refused when an earlier edit merged that paragraph into a neighbour (list the page again); the result's stale_paragraphs names the numbers gone. Undoable.")
            .cmd("edit.edit_text")
            .with(schema(
                json!({ "doc": doc(), "page": { "type": "integer", "minimum": 1 }, "line": { "type": "integer", "minimum": 1 },
                    "paragraph": { "type": "integer", "minimum": 1 },
                    "font_resource": { "type": "string", "description": "Paragraphs: source/full page resource or bundled document-font choice from text_fonts (builtin:thai selects the bundled Thai face); also accepts text_font_import resources." },
                    "ranges": { "type": "array", "maxItems": 1024, "items": { "type": "object", "properties": {"range":{"type":"array","items":{"type":"integer","minimum":0},"minItems":2,"maxItems":2},"font":{"type":"string","enum":["helvetica","times","courier"]},"bold":{"type":"boolean"},"italic":{"type":"boolean"},"font_resource":{"type":"string"},"size":{"type":"number","exclusiveMinimum":0},"color":{"type":"string"},"underline":{"type":"boolean"},"char_spacing":{"type":"number"},"scale":{"type":"number"},"rise":{"type":"number","description":"Text rise in points, positive up (superscript), negative down (subscript)."}},"required":["range"]}, "description":"Disjoint UTF-8 byte ranges in replacement text; unspecified source formatting survives." },
                    "text": { "type": "string" },
                    "font": { "type": "string", "enum": ["helvetica", "times", "courier"] },
                    "bold": { "type": "boolean" },
                    "italic": { "type": "boolean" },
                    "size": { "type": "number", "exclusiveMinimum": 0 },
                    "color": { "type": "string", "description": "#rrggbb" },
                    "align": { "type": "string", "enum": ["left", "center", "right", "justify"] },
                    "aligns": { "type": "array", "maxItems": 4096, "items": { "type": "string", "enum": ["left", "center", "right", "justify", "inherit"] }, "description": "Each paragraph's (line's) own alignment, by index; inherit (or legacy null) follows align." },
                    "underline": { "type": "boolean" },
                    "line_spacing": { "type": "number", "description": "Multiple of the font size (1.2 is ordinary)." },
                    "paragraph_spacing": { "type": "number", "description": "Points between paragraphs (a line break in text starts one), beyond the line spacing; unset, half the size for a paragraph the page did not have (rows it had keep their space); 0 is none." },
                    "dx": { "type": "number", "description": "Paragraph only: move right by this many points (negative: left)." },
                    "dy": { "type": "number", "description": "Paragraph only: move up by this many points (negative: down)." },
                    "width": { "type": "number", "description": "Paragraph only: rewrap to this width in points (dragging the box's edge)." },
                    "char_spacing": { "type": "number", "description": "Points." },
                    "scale": { "type": "number", "description": "Horizontal scale in percent." } }),
                &["doc", "page"],
            )),
        t("text_script", "Superscript or subscript", "Format text ▸ Superscript or Subscript on one paragraph (paragraph, from text_paragraphs), or on range [start, end): UTF-8 byte offsets of its editor_text. By default (mode rise) the text keeps its characters and font and is drawn smaller (0.6 × the size around it) on a raised or lowered baseline (text rise Ts: +0.34 × that size for superscript, −0.18 for subscript; size_ratio, superscript_rise and subscript_drop change these), so Find, copy and extraction still read the plain characters; text whose every run is already in that script goes back to the baseline at the size around it, and a mixed selection takes the script. Mode characters instead converts the characters to their Unicode superscript or subscript forms (2 → ², 2 → ₂; the font must have those glyphs, and extracted text contains them); text already in that script goes back to plain characters. Characters Unicode has no such form for (q, a space) stay unchanged and do not determine the selection's script state. Mixed plain and target-script characters normalize to that script, then to plain text on the next call (H₂2 → H₂₂ → H22); use Undo to restore the exact prior text. Mathematical minus U+2212 has its own mapping; ASCII hyphen-minus stays unchanged. Refused when nothing would change, and in either mode on a paragraph with hidden text (rendering mode 3, an OCR layer) in any of its runs, which is left unchanged rather than drawn. The paragraph is then rewritten as text_edit rewrites it, with the same result fields. Undoable.")
            .cmd("edit.edit_text")
            .with(schema(
                json!({ "doc": doc(), "page": { "type": "integer", "minimum": 1 }, "paragraph": { "type": "integer", "minimum": 1 },
                    "script": { "type": "string", "enum": ["superscript", "subscript"] },
                    "mode": { "type": "string", "enum": ["rise", "characters"], "description": "rise (default): raise or lower the run, characters unchanged. characters: convert to the Unicode superscript or subscript forms." },
                    "size_ratio": { "type": "number", "exclusiveMinimum": 0, "maximum": 1, "description": "mode rise: the run's size as a share of the size around it (default 0.6). The PDF standard sets no value." },
                    "superscript_rise": { "type": "number", "minimum": 0, "maximum": 1, "description": "mode rise: how far a superscript is raised, as a share of the size around it (default 0.34); at least 0.01 to raise text as superscript (any value from 0 clears text already in superscript)." },
                    "subscript_drop": { "type": "number", "minimum": 0, "maximum": 1, "description": "mode rise: how far a subscript is lowered, as a share of the size around it (default 0.18); at least 0.01 to lower text as subscript (any value from 0 clears text already in subscript)." },
                    "range": { "type": "array", "items": { "type": "integer", "minimum": 0 }, "minItems": 2, "maxItems": 2, "description": "UTF-8 byte offsets [start, end) of the paragraph's editor_text; the whole paragraph when omitted." } }),
                &["doc", "page", "paragraph", "script"],
            )),
        t("doc_revisions", "List revisions", "List the document's saved revisions (oldest first): each incremental update is one. Returns revision number, where it ends in the file and its size, and which signatures sign exactly that revision.")
            .with(schema(json!({ "doc": doc() }), &["doc"])),
        t("doc_open_revision", "Open a revision", "Open saved revision `revision` (1 = the oldest) of a document as a new, unsaved document, to see the file as it was then.")
            .with(schema(json!({ "doc": doc(), "revision": { "type": "integer", "minimum": 1 } }), &["doc", "revision"])),
        t("doc_optimize", "Optimize PDF", "Write an optimized copy to `path` (Acrobat's PDF Optimizer). preset: standard (default; Reduce File Size's choices) or mobile (images to 96 ppi above 144, JPEG high quality); the options below change it. compatibility: retain (default; keeps the document's version, or 1.5 when object streams are written), 1.4, 1.5, 1.6, 1.7 or 2.0. merge_fragments (default true) first puts a page picture drawn as many stacked image strips (as some PDF printers write it) back together into one image, so it can be resampled (merged_images, fragments_merged). color / gray: { downsample, ppi, above_ppi, compression: jpeg|zip|retain, quality 1–100 } (defaults: downsample to 150 ppi above 225, JPEG 60). mono: { downsample, ppi, above_ppi, compression: ccitt_g4|jbig2|retain } for black-and-white images and image masks (default: averaged down to 300 ppi above 450 ppi, counted in images_resampled; stored losslessly as CCITT Group 4 or JBIG2 (or 1-bit Flate, once resampled or packed from more bits) when that is smaller, up to 16 JBIG2 images sharing one symbol dictionary (/JBIG2Globals) where that is smaller still (image masks and DeviceGray images named directly, of at most 64 Mi pixels, which redaction can store again without it), Group 3 fax images, JBIG2 images, black-and-white RGB and indexed images using only palette entries 0 and 1 among them, counted in images_recompressed; a picture's stencil /Mask and one-bit /SMask are stored again the same way, at their size, not resampled and sharing no dictionary, counted as images; retain resamples only, a CCITT image staying CCITT, a JBIG2 image JBIG2 and any other becoming Flate). Images past what one run may decode stay as they are, counted in images_refused; streams it only stores with Flate past that stay LZW, uncounted. Images are measured where pages draw them and replaced only when smaller. discard_*: thumbnails (default true), alternate_images (true), tags, search_index (removes the catalog's /PieceInfo entries whose application name contains \"index\" in any letter case; search_indexes), print_settings (entries removed: print_settings), form_actions (submit, import and reset actions removed: form_actions; the fields and links stay, and the actions chained after one still run); flate_unencoded (true); object_streams (default true; always off for 1.4); lzw_to_flate (true) decodes LZW streams and stores them with Flate instead, leaving any it cannot decode unchanged (lzw_streams counts the streams converted); flate_predictor: off (default), png or auto PNG-predicts the image samples stored with Flate (colour and grey images set to zip, which are then stored again at their size if they are 8-bit and eligible for recompression (a JPEG one set to zip is converted to Flate with or without this option), the soft mask of any colour or grey image it resamples, JPEG ones included, 1-bit Flate images, and unfiltered images flate_unencoded compresses), auto only where that is smaller (images_predicted); remove_invalid_links and remove_unreferenced_dests (true); discard_external_refs takes GoToR, GoToE, Launch and ImportData actions, and Thread actions with /F, out of links and bookmarks, removes a link left with nothing to do, and keeps links within the document and web links (external_links, external_bookmarks); images and forms the pages list but never draw are always dropped (unused_xobjects). discard: Remove Hidden Information categories (metadata, attachments, comments, form-fields, hidden-text, hidden-layers, bookmarks, links-actions-scripts, private-data). Signed documents are refused, and so is a copy that does not reopen with its pages (nothing is written), as doc_save refuses one, and so are documents whose security doesn't allow changes. target_bytes (optional): if the copy is larger, retry with up to 5 progressively stronger image settings (downsample to at most 110, 96, 72, 54, 36 ppi, applied to colour and grey images; images set to JPEG also get JPEG quality at most 45, 35, 28, 20, 12, while zip and retain images keep their encoding and only get the lower ppi) and stop at the first copy that fits; reports target_reached, attempts and target_settings, and writes the smallest copy with target_reached false when none fits. A stronger attempt whose smaller copy does not reopen ends the retries, and the smallest copy that reopened is written. Without it nothing changes. The open document is unchanged.")
            .cmd("optimize.advanced")
            .with(schema(
                json!({
                    "doc": doc(),
                    "path": { "type": "string" },
                    "preset": { "type": "string", "enum": ["standard", "mobile"] },
                    "compatibility": { "type": "string", "enum": ["retain", "1.4", "1.5", "1.6", "1.7", "2.0"] },
                    "merge_fragments": { "type": "boolean" },
                    "color": { "type": "object" },
                    "gray": { "type": "object" },
                    "mono": { "type": "object" },
                    "target_bytes": { "type": "integer", "minimum": 1 },
                    "discard_thumbnails": { "type": "boolean" },
                    "discard_alternate_images": { "type": "boolean" },
                    "discard_tags": { "type": "boolean" },
                    "discard_search_index": { "type": "boolean" },
                    "discard_print_settings": { "type": "boolean" },
                    "discard_form_actions": { "type": "boolean" },
                    "flate_unencoded": { "type": "boolean" },
                    "object_streams": { "type": "boolean" },
                    "lzw_to_flate": { "type": "boolean" },
                    "flate_predictor": { "type": "string", "enum": ["off", "png", "auto"] },
                    "remove_invalid_links": { "type": "boolean" },
                    "remove_unreferenced_dests": { "type": "boolean" },
                    "discard_external_refs": { "type": "boolean" },
                    "discard": { "type": "array", "items": { "type": "string" } },
                }),
                &["doc", "path"],
            )),
        t("doc_flatten", "Flatten", "Merge comment and/or form field appearances into the page content, so they print and display everywhere but can no longer be edited. Flattening the fields of an XFA form also takes the XFA out (its template, data and scripts), so Adobe's viewers show the baked pages rather than laying the form out again. Undoable until saved.")
            .destructive()
            .with(schema(json!({ "doc": doc(), "comments": { "type": "boolean", "description": "Default true." }, "fields": { "type": "boolean", "description": "Default true." } }), &["doc"])),
        t(
            "xfa_to_static",
            "Convert an XFA form to a static form",
            "Make an XFA form an ordinary PDF form: the XFA packets (template, data, scripts) and PdfCraft's private keys go; the pages as laid out and the fields with their values stay, so every viewer shows the same form and none lays it out again. Its scripts no longer run. Undoable until saved.",
        )
        .destructive()
        .with(schema(json!({ "doc": doc() }), &["doc"])),
        t("edit_undo", "Undo", "Undo the last edit of a document.").cmd("edit.undo").with(schema(json!({ "doc": doc() }), &["doc"])),
        t("edit_redo", "Redo", "Redo the last undone edit of a document.").cmd("edit.redo").with(schema(json!({ "doc": doc() }), &["doc"])),
        t("command_list", "List commands", "Every registered PdfCraft command with its menu, shortcut, whether it is enabled now, and the tool that automates it.")
            .ro()
            .with(schema(json!({ "doc": doc(), "filter":{"type":"string"}, "enabled_only":{"type":"boolean"} }), &[])),
        t("command_run", "Run a command", "Run a registry command through its headless tool. Pass that tool's arguments in params (see command_list). Unknown params are ignored with warnings; path confinement still applies.")
            .destructive().with(schema(json!({"id":{"type":"string"},"params":{"type":"object"}}), &["id"])),
        t("command_batch", "Run several commands", "Run steps in order (at most 1000). Returns completed/failed counts and per-step ok/result/error; stop_on_error defaults to true.")
            .destructive().with(schema(json!({"steps":{"type":"array","items":schema(json!({"id":{"type":"string"},"params":{"type":"object"}}), &["id"])},"stop_on_error":{"type":"boolean"}}), &["steps"])),
        t("doc_inspect", "Inspect open documents", "With doc, return doc_info; otherwise return information for every open document (empty documents array when none are open).")
            .ro().with(schema(json!({"doc":doc()}), &[])),
        t("render_preview", "Render a preview", "Render a PNG bounded by max_side (default 1024), without changing or saving the document. Page defaults to 1; doc may be omitted when exactly one document is open. Render warnings follow the image as page_render gives them.")
            .ro().with(schema(json!({"doc":doc(),"page":{"type":"integer","minimum":1},"max_side":{"type":"integer","minimum":1,"maximum":4096}}), &[])),
    ]
}

static TOOLS: std::sync::LazyLock<Vec<ToolDef>> = std::sync::LazyLock::new(tools);

pub(crate) fn find(name: &str) -> Option<&'static ToolDef> {
    TOOLS.iter().find(|t| t.name == name)
}

/// Commands a tool runs besides its own [`ToolDef::command`], each with the argument that makes
/// the tool do what the command does: Update header & footer is `doc_header_footer`'s `update`.
const MORE_COMMANDS: &[(&str, &str, &str)] =
    &[("edit.header_footer.update", "doc_header_footer", "update"), ("page.duplicate_before", "page_duplicate", "at")];

pub(crate) fn tool_for_command(id: &str) -> Option<&'static str> {
    let more = || MORE_COMMANDS.iter().find(|(command, ..)| *command == id).map(|(_, tool, _)| *tool);
    TOOLS.iter().find(|t| t.command == Some(id)).map(|t| t.name).or_else(more)
}

/// The argument command `id` needs, when its tool does something else without it.
pub(crate) fn command_needs(id: &str) -> Option<&'static str> {
    MORE_COMMANDS.iter().find(|(command, ..)| *command == id).map(|(.., arg)| *arg)
}

/// Reject unknown and missing arguments (types are checked when each value is read).
pub(crate) fn check_args(def: &ToolDef, args: &Value) -> Result<(), ToolError> {
    let obj = args.as_object().ok_or_else(|| ToolError::InvalidArgs("arguments must be a JSON object".into()))?;
    let props = def.input_schema["properties"].as_object().cloned().unwrap_or_default();
    if let Some(k) = obj.keys().find(|k| !props.contains_key(*k)) {
        let known: Vec<&str> = props.keys().map(String::as_str).collect();
        return Err(ToolError::InvalidArgs(format!("{}: unknown argument {k:?} (expected: {})", def.name, known.join(", "))));
    }
    for r in def.input_schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        if obj.get(r).is_none_or(Value::is_null) {
            return Err(ToolError::InvalidArgs(format!("{}: missing argument {r}", def.name)));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    /// Each extra command is a registered one, run by a tool that takes the argument it needs.
    #[test]
    fn more_commands_name_real_commands_tools_and_arguments() {
        for (command, tool, arg) in super::MORE_COMMANDS {
            assert!(pdfcraft_engine::commands::command(command).is_some(), "{command} is not registered");
            assert!(super::TOOLS.iter().all(|t| t.command != Some(*command)), "{command} already has a tool");
            let def = super::find(tool).unwrap_or_else(|| panic!("{tool} is not a tool"));
            assert!(def.input_schema["properties"].get(*arg).is_some(), "{tool} takes no {arg}");
            assert_eq!(super::tool_for_command(command), Some(*tool));
        }
    }
}
