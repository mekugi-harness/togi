//! Every rule against small pages laid out through the real pipeline: one that
//! must be reported and near misses that must stay silent.

use crate::Checker;
use crate::layout;
use crate::rules::{RULES, Rule};
use std::collections::BTreeSet;

fn findings(checker: &Checker<'_>, body: &str) -> Vec<crate::Finding> {
    let html = format!(
        "<!doctype html><html><head><style>
        *{{box-sizing:border-box;margin:0;padding:0}} body{{background:#0a0a0a;color:#eee;font:14px sans-serif}}
        ul{{list-style:none}} .card{{background:#262626;border-radius:8px}}
        </style></head><body>{body}</body></html>"
    );
    let state = serde_json::from_value(serde_json::json!({
        "id": "/", "source": "", "status": "rendered", "note": "",
        "html": html, "width": 800, "css": []
    }))
    .unwrap();
    let checked = checker.state(&state, &mut Default::default());
    crate::merge(vec![checked], &mut Default::default())
}

struct Case {
    rule: Rule,
    bad: &'static str,
    good: &'static [&'static str],
}

const CASES: &[Case] = &[
    Case {
        rule: Rule::FocusBorder,
        bad: "<style>input:focus{outline:2px solid #88f}</style><input style='width:200px;height:32px'>",
        good: &[
            "<style>input{border:0;background:#222}input:focus{outline:none;background:#333}</style><input style='width:200px;height:32px'>",
        ],
    },
    Case {
        // The first item keeps the divider meant for the gaps between items.
        rule: Rule::StrayDivider,
        bad: "<style>.g{border-top:1px solid #444;padding:12px 0}</style><div><p>Applying matches</p><div class=g>One</div><div class=g>Two</div></div>",
        good: &[
            "<style>.g+.g{border-top:1px solid #444}.g{padding:12px 0}</style><div><p>Applying matches</p><div class=g>One</div><div class=g>Two</div></div>",
            "<style>.g{border-top:1px solid #444;padding:12px 0}</style><div><h2>Items</h2><div class=g>One</div><div class=g>Two</div></div>",
            "<style>.g{border-top:1px solid #444;padding:12px 0}</style><div><h2>Items</h2><div class=g>One</div><p hidden>Hidden</p><p style='position:fixed'>Overlay</p><div class=g>Two</div></div>",
            "<style>li{border-bottom:1px solid #444;padding:12px 0}</style><ul><li>One</li><li><b>Two</b></li><li>Three</li></ul>",
        ],
    },
    Case {
        rule: Rule::DoubleDivider,
        bad: "<div style='border-bottom:1px solid #555;padding:8px'>Head</div><div style='border-top:1px solid #555;padding:8px'>Body</div>",
        good: &[
            "<div style='border-bottom:1px solid #555;padding:8px'>Head</div><div style='padding:8px'>Body</div>",
        ],
    },
    Case {
        rule: Rule::NestedBorder,
        bad: "<div style='border:1px solid #555;padding:12px'><div style='border:1px solid #555;padding:12px;height:60px'>Inner</div></div>",
        good: &["<div class=card style='padding:12px'><p>Inner</p></div>"],
    },
    Case {
        rule: Rule::BorderStack,
        bad: "<div class=card style='border:1px solid #555;padding:12px;height:60px'>Card</div>",
        good: &[
            "<div class=card style='padding:12px;height:60px'>Card</div>",
            "<button class=card style='border:1px solid #555;width:200px;height:60px'>Pick</button>",
            "<p style='width:200px;line-height:26px'>Use <code class=card style='border:1px solid #555'>a long inline code span that wraps over lines</code></p>",
            // An accent outline shows which of the two is chosen.
            "<div class=card style='border:2px solid #66f;height:60px'>Chosen</div><div class=card style='border:2px solid transparent;height:60px'>Other</div>",
        ],
    },
    Case {
        // A spread shadow draws the same line as a border.
        rule: Rule::BorderStack,
        bad: "<div class=card style='box-shadow:0 0 0 1px rgb(90,90,90);height:60px'>Card</div>",
        good: &["<div class=card style='box-shadow:0 4px 12px rgb(0,0,0);height:60px'>Card</div>"],
    },
    Case {
        rule: Rule::TextContrast,
        // Warning badge: a tint of the label colour over a light surface.
        bad: "<div style='background:oklch(0.982 0 0);--warning:oklch(0.68 0.16 74)'><span style='display:inline-flex;background:color-mix(in oklab,var(--warning) 15%,transparent);color:var(--warning)'>Pending</span></div>",
        good: &[
            "<div style='background:oklch(0.982 0 0);--warning:oklch(0.50 0.145 68)'><span style='display:inline-flex;background:color-mix(in oklab,var(--warning) 15%,transparent);color:var(--warning)'>Pending</span></div>",
            "<p style='color:#909090;background:white'>Muted text</p>",
        ],
    },
    Case {
        rule: Rule::TextContrast,
        bad: "<div class=card style='color:rgb(255 255 255 / 20%)'><p>Update failed</p></div>",
        good: &[
            "<div class=card style='color:rgb(255 255 255 / 80%)'><p>Update failed</p></div>",
            "<button disabled style='color:#222;background:#111'>Save</button>",
            "<div aria-disabled=true><p style='color:#222'>Save</p></div>",
            "<p style='color:transparent'>Placeholder</p>",
            "<p style='color:#222;overflow:hidden;height:3px'>Clipped</p>",
            "<div style='position:relative;height:40px'><p style='color:#222;position:absolute;background:#111;clip:rect(0,0,0,0)'>Read more</p></div>",
            "<div style='position:relative;height:40px'><p style='color:#222;position:absolute;background:#111;left:-999px'>Read more</p></div>",
            "<div style='opacity:.4'><p style='color:#222'>Dimming</p></div>",
            "<p style='color:#222;-webkit-text-fill-color:white'>Custom fill</p>",
            "<p style='color:#222;mix-blend-mode:difference'>Blended</p>",
            "<p style='color:#222;backdrop-filter:invert(1)'>Inverted</p>",
            "<p style='color:#222;mask-image:linear-gradient(transparent,black)'>Masked</p>",
            "<p aria-hidden=true style='color:#222'>Decoration</p>",
            "<p style='color:#222;clip-path:inset(50%)'>Read more</p>",
            "<p style='color:#222;text-shadow:0 0 2px white'>Title</p>",
            "<div style='background:linear-gradient(white,silver)'><p style='color:#222'>Title</p></div>",
            "<div style='filter:invert(1)'><p style='color:#222'>Inverted</p></div>",
            "<div style='position:relative'><div style='position:absolute;inset:0;background:white'></div><p style='position:relative;color:#222'>Overlay</p></div>",
            "<div style='position:relative'><div style='position:absolute;inset:0'><div style='background:white;height:40px'></div></div><p style='position:relative;color:#222'>Nested overlay</p></div>",
            "<style>body{background:transparent}</style><p style='color:#222'>Unknown canvas</p>",
        ],
    },
    Case {
        rule: Rule::BorderBox,
        bad: "<div style='border:1px solid #555;padding:12px;height:60px'>Card</div>",
        good: &["<div style='padding:12px;height:60px'>Card</div>"],
    },
    Case {
        rule: Rule::InsetMismatch,
        bad: "<div><div style='padding:12px 16px'>Applying matches</div><section><h3>Similar images</h3></section></div>",
        good: &[
            "<div><div style='padding:12px 0'>Applying matches</div><section><h3>Similar images</h3></section></div>",
            "<div><div style='height:40px;background:#334'></div><div style='padding:12px 16px'>Caption under a full-width bar</div></div>",
            // The status lines up with the label after the leading dot.
            "<div><div style='display:flex;gap:8px'><i style='width:8px;height:8px;background:#5c5'></i><b>worker</b></div><div style='padding-left:16px'>Done</div></div>",
        ],
    },
    Case {
        rule: Rule::StackedPadding,
        bad: "<div class=card style='padding:16px'><div style='padding:16px'>Twice</div></div>",
        good: &["<div class=card style='padding:16px'><div>Once</div></div>"],
    },
    Case {
        rule: Rule::UnevenPadding,
        bad: "<div class=card style='padding:8px 16px 32px'><p>Lopsided</p></div>",
        good: &[
            "<div class=card style='padding:16px'><p>Even</p></div>",
            "<div class=card><div style='padding:12px 16px'>Header</div><div style='padding:56px 16px;text-align:center'>Nothing yet</div></div>",
        ],
    },
    Case {
        rule: Rule::UnnamedAction,
        bad: "<button role=tab tabindex=-1><svg aria-hidden=true width=16 height=16></svg><span style='display:none'>Photos</span></button>",
        good: &[
            "<button role=tab tabindex=-1><svg aria-hidden=true width=16 height=16></svg><span style='position:absolute;width:1px;height:1px;overflow:hidden;clip-path:inset(50%)'>Photos</span></button>",
            "<button><svg width=16 height=16><title>Photos</title></svg></button>",
            "<button aria-label=Photos><svg width=16 height=16></svg></button>",
            "<button title=Photos><svg width=16 height=16></svg></button>",
            "<button aria-labelledby='this photos' id=this><svg width=16 height=16></svg></button><span hidden id=photos>Photos</span>",
            "<button id=photos><svg width=16 height=16></svg></button><label for=photos>Photos</label>",
            "<label>Photos<button><svg width=16 height=16></svg></button></label>",
            "<a href='/'><img width=16 height=16 alt=Photos></a>",
            "<span role=button><svg width=16 height=16></svg><span><b>Photos</b></span></span>",
            "<div aria-hidden=true><button><svg width=16 height=16></svg></button></div>",
            "<button><svg style='display:none' width=16 height=16></svg></button>",
            "<a><svg width=16 height=16></svg></a>",
            "<button><span style='opacity:0'>Photos</span><svg width=16 height=16></svg></button>",
            "<button><svg width=16 height=16 aria-label=Photos></svg></button>",
            "<div inert><button><svg width=16 height=16></svg></button></div>",
            "<button><img width=128 height=128 alt=''></button>",
        ],
    },
    Case {
        // A missing colour utility leaves the named status indicator bare.
        rule: Rule::EmptyBox,
        bad: "Thread<span role=img aria-label=Unread
              style='position:absolute;width:8px;height:8px'></span>",
        good: &[
            "Thread<span role=img aria-label=Unread style='display:inline-block;width:8px;height:8px;background:#f34'></span>",
            "Thread<span role=img aria-label=Unread style='display:inline-block;width:8px;height:8px;border:1px solid red'></span>",
            "Thread<span style='display:inline-block;width:8px;height:8px'></span>",
            "<style>span::before{content:'!'}</style><p>Thread<span role=img aria-label=Unread style='display:inline-block;width:8px;height:8px'></span></p>",
        ],
    },
    Case {
        rule: Rule::EmptyBox,
        bad: "<div style='border:1px solid #555;height:40px'></div>",
        good: &["<div contenteditable=true><ul><li style='height:20px'></li></ul></div>"],
    },
    Case {
        rule: Rule::TextSpill,
        bad: "<div style='width:100px;overflow:hidden;white-space:nowrap'>Much longer than its box can hold</div>",
        good: &[
            "<div style='width:100px;overflow:hidden;white-space:nowrap;text-overflow:ellipsis'>Much longer than its box can hold</div>",
            "<div style='width:100px;overflow-x:auto;white-space:nowrap'>Much longer than its box can hold</div>",
        ],
    },
    Case {
        // A title can lose even the ellipsis beside a fixed-width action.
        rule: Rule::TextSpill,
        bad: "<div style='display:flex;width:100px'>
              <span style='overflow:hidden;white-space:nowrap;text-overflow:ellipsis'>All Photos</span>
              <button style='flex:0 0 100px'>Upload</button></div>",
        good: &[
            "<div style='display:flex'><span style='width:1px;height:1px;overflow:hidden'>Folders</span><button>Upload</button></div>",
            "<div style='display:flex'><span style='display:none'>Folders</span><button>Upload</button></div>",
            "<div style='width:0;overflow:hidden'><div style='display:flex'>
             <span style='overflow:hidden;white-space:nowrap;text-overflow:ellipsis'>Folders</span>
             <button>Upload</button></div></div>",
            "<div style='display:flex'><span aria-hidden=true style='width:0;overflow:hidden'>Folders</span><button>Upload</button></div>",
        ],
    },
    Case {
        rule: Rule::TextSpill,
        bad: "<p style='height:22px;line-height:20px;overflow:hidden'>Report<br>details</p>",
        good: &[
            "<p style='height:22px;line-height:20px;overflow:auto'>Report<br>details</p>",
            "<style>p{display:-webkit-box;-webkit-box-orient:vertical;-webkit-line-clamp:1;height:22px;line-height:20px;overflow:hidden}</style><p>Report<br>details</p>",
            "<p style='line-clamp:1;height:22px;line-height:20px;overflow:hidden'>Report<br>details</p>",
            "<div style='height:20px;overflow:hidden'><p style='position:absolute;top:10px'>Popup</p></div>",
            "<div style='height:20px;overflow:hidden'><p style='margin-top:24px'>Hidden panel</p></div>",
        ],
    },
    Case {
        rule: Rule::TextSpill,
        bad: "<div style='overflow:hidden'><p style='margin-left:-22px'>First label</p></div>",
        good: &["<div style='overflow-x:auto'><p style='width:1200px'>Read all</p></div>"],
    },
    Case {
        rule: Rule::TextSpill,
        bad: "<div style='overflow:hidden'><p style='margin-top:-10px;line-height:24px'>Label</p></div>",
        good: &["<p style='line-height:24px;height:24px;overflow:hidden'>Label</p>"],
    },
    Case {
        rule: Rule::BrokenWrap,
        bad: "<div style='width:10px;word-break:break-all'>Task Results</div>",
        good: &["<pre>id\n12\n34\n56</pre>", "<div style='width:16px'>a b c d e f g h</div>"],
    },
    Case {
        rule: Rule::BrokenWrap,
        bad: "<div style='width:10px;word-break:break-all'>Dependencies</div>",
        good: &["<div style='width:200px'>Dependencies</div>"],
    },
    Case {
        rule: Rule::TextOverlap,
        bad: "<p>First line of text</p><p style='margin-top:-14px'>Second line of text</p>",
        good: &["<p>First line of text</p><p>Second line of text</p>"],
    },
    Case {
        rule: Rule::RowOutlier,
        bad: "<style>.r{display:flex;justify-content:space-between;height:32px}</style><div><div class=r>A<button>Edit</button></div><div class=r>B<button>Edit</button></div><div class=r style='padding-right:12px'>C<button>Edit</button></div></div>",
        good: &[
            "<style>.r{display:flex;justify-content:space-between;height:32px}</style><div><div class=r>A<button>Edit</button></div><div class=r>B<button>Edit</button></div><div class=r>C<button>Edit</button></div></div>",
        ],
    },
    Case {
        rule: Rule::BoxSpill,
        bad: "<div class=card style='display:flex;width:120px'>
              <button style='flex:0 0 80px'>Select</button>
              <button style='flex:0 0 80px'>Delete</button></div>",
        good: &[
            "<div class=card style='display:flex;flex-wrap:wrap;width:120px'>
             <button style='flex:0 0 80px'>Select</button>
             <button style='flex:0 0 80px'>Delete</button></div>",
            "<div class=card style='width:120px;overflow:auto'><button style='width:160px'>Select</button></div>",
            "<div class=card style='width:120px'><button style='position:absolute;left:95px'>Popover</button></div>",
        ],
    },
    Case {
        rule: Rule::BoxSpill,
        bad: "<form style='height:100px;overflow:auto'><div style='height:92px'></div>
              <button type=submit style='height:44px'>Send</button></form>",
        good: &[
            "<form style='height:100px;overflow:auto'><div style='height:92px'></div>
             <button type=button style='height:44px'>More</button></form>",
            "<form><div style='height:592px'></div><button type=submit>Send</button></form>",
            "<section style='overflow:auto;height:100px'><div style='height:180px'></div>
             <form><button type=submit>Send</button></form></section>",
        ],
    },
    Case {
        rule: Rule::BoxSpill,
        bad: "<section style='height:120px;overflow-y:scroll'><form>
              <div style='height:220px'></div><button>Send</button></form></section>",
        good: &[
            "<section style='height:120px;overflow-y:scroll'><form>
             <div style='height:220px'></div><footer style='position:sticky;bottom:0'>
             <button>Send</button></footer></form></section>",
            "<section style='height:120px;overflow-y:scroll'><form>
             <div style='height:64px'></div><button>Send</button></form></section>",
            "<form style='height:120px;overflow:auto'><div style='height:180px'></div>
             <footer style='position:sticky;bottom:8px;overflow:hidden'>
             <button>Send</button></footer></form>",
        ],
    },
    Case {
        rule: Rule::BoxSpill,
        bad: "<section style='height:120px;overflow:auto'><form>
              <div style='height:180px'></div><footer>
              <button style='position:sticky;bottom:0'>Send</button></footer></form></section>",
        good: &[
            "<section style='height:120px;overflow:auto'><form>
             <div style='height:180px'></div><button style='position:sticky;bottom:0'>
             Send</button></form></section>",
        ],
    },
    Case {
        rule: Rule::BoxSpill,
        bad: "<div style='height:104px;overflow:clip'><form style='height:140px;overflow:auto'>
              <div style='height:180px'></div><footer style='position:sticky;bottom:0'>
              <input type=submit value=Send style='width:80px;height:44px'></footer></form></div>",
        good: &[
            "<div style='height:140px;overflow:clip'><form style='height:140px;overflow:auto'>
             <div style='height:180px'></div><footer style='position:sticky;bottom:0'>
             <input type=submit value=Send style='width:80px;height:44px'></footer></form></div>",
        ],
    },
    Case {
        rule: Rule::BoxSpill,
        bad: "<section style='height:40px;overflow:hidden'><button style='height:64px'>Submit</button></section>",
        good: &[
            "<section style='height:40px;overflow:auto'><button style='height:64px'>Submit</button></section>",
            "<div aria-hidden=true style='overflow:hidden;width:100px'><button style='width:130px'>Item</button></div>",
            "<div style='width:0;overflow:hidden'>
             <div class=card style='width:48px'><button style='width:100px'>Item</button></div></div>",
        ],
    },
    Case {
        rule: Rule::BoxSpill,
        bad: "<button style='display:flex;width:60px;height:60px'><img width=60 height=120></button>",
        good: &[
            "<button style='overflow:hidden;width:60px;height:60px'><img width=60 height=120></button>",
            "<button style='width:60px;height:60px'><img width=50 height=50></button>",
        ],
    },
    Case {
        rule: Rule::BoxSpill,
        bad: "<div><table style='width:980px'><tr><td>Wide</td></tr></table></div>",
        good: &[
            "<div style='overflow-x:auto'><table style='width:980px'><tr><td>Wide</td></tr></table></div>",
            "<div style='overflow:hidden'><img width=1200 height=200></div>",
            "<div style='width:980px' hidden>Off</div>",
            "<div style='position:fixed;left:-960px;width:960px'>Drawer</div>",
        ],
    },
    Case {
        rule: Rule::PeerSize,
        bad: "<div style='display:flex;gap:4px'>
              <button class=tool><svg width=14 height=14></svg></button>
              <button class=tool><svg width=18 height=18></svg></button></div>",
        good: &[
            "<div style='display:flex;gap:4px'>
             <button><svg width=16 height=16></svg></button>
             <button><svg width=16 height=16></svg></button></div>",
            "<div style='display:flex'><button style='font-size:12px'>Today</button>
             <button style='font-size:16px;background:blue'>Create event</button></div>",
            "<div style='display:flex;gap:80px'><button style='font-size:12px'>Help</button>
             <button style='font-size:16px'>Sign in</button></div>",
            "<div style='display:flex;flex-direction:column'>
             <button style='font-size:16px'>Start</button>
             <button style='font-size:12px'>Advanced</button></div>",
            "<div style='display:flex'><button aria-haspopup=menu style='font-size:12px'>More</button>
             <button style='font-size:16px'>Send</button></div>",
            "<div style='display:flex'><button class=tool><svg width=16 height=16></svg></button>
             <button class=tool><svg width=12 height=12></svg>Filters</button></div>",
            "<div style='display:flex'><button class=tool><svg width=16 height=16></svg>Search</button>
             <button class=tool>Options<svg width=12 height=12></svg></button></div>",
            "<div style='display:flex'><button style='display:flex;font-size:12px'>
             <span style='font-size:14px'>Inbox</span><span>2</span></button>
             <button style='display:flex;font-size:14px'>
             <span>Sent</span><span>7</span></button></div>",
        ],
    },
    Case {
        rule: Rule::CrowdedActions,
        bad: "<div style='display:flex'><button style='width:40px;height:36px'>A</button>
              <button style='width:40px;height:36px;margin-left:-14px'>B</button></div>",
        good: &[
            "<div style='display:flex'><button>Save</button><button style='margin-left:-1px'>More</button></div>",
            "<div style='display:flex'><button>Open</button><button style='position:absolute'>Close</button></div>",
            "<p><a href='/a'>1</a><a href='/b'>2</a></p>",
        ],
    },
    Case {
        rule: Rule::CrowdedActions,
        bad: "<style>button{width:18px;height:18px}</style>
              <div style='display:flex'><button>A</button><button>B</button></div>",
        good: &[
            "<style>button{width:18px;height:18px}</style>
             <div style='display:flex;gap:10px'><button>A</button><button>B</button></div>",
            "<style>button{width:28px;height:28px}svg{width:12px;height:12px}</style>
             <div style='display:flex'><button><svg></svg></button><button><svg></svg></button></div>",
            "<div style='display:flex'><button>A</button><button disabled>B</button></div>",
        ],
    },
    Case {
        rule: Rule::RowAlignment,
        bad: "<div style='display:flex;align-items:start;gap:8px'>
              <svg width=14 height=14></svg><span style='line-height:28px'>Details</span></div>",
        good: &[
            "<div style='display:flex;align-items:center;gap:8px'>
             <svg width=14 height=14></svg><span style='line-height:28px'>Details</span></div>",
            "<div style='display:flex;align-items:center;gap:8px'>
             <svg width=16 height=16></svg><span>Heading<br>Subtitle</span></div>",
            "<div style='display:flex;align-items:start;gap:8px'>
             <img width=48 height=48><span>Avatar</span></div>",
        ],
    },
    Case {
        rule: Rule::WrappedAction,
        bad: "<div style='display:flex;flex-wrap:wrap;width:240px;gap:6px'>
              <span style='overflow:hidden;text-overflow:ellipsis;white-space:nowrap'>long-path-to-the-current-document.txt</span>
              <button>Diff</button></div>",
        good: &[
            "<div style='display:flex;flex-wrap:wrap;width:240px'><span style='overflow:hidden;text-overflow:ellipsis'>File</span><button>Diff</button></div>",
            "<div style='display:flex;width:240px'><span style='overflow:hidden;text-overflow:ellipsis;white-space:nowrap'>long-path-to-the-current-document.txt</span><button>Diff</button></div>",
            "<div style='display:flex;flex-wrap:wrap;width:240px'><span>This text should stay fully readable on its own line.</span><button>More</button></div>",
            "<div style='display:flex;flex-direction:column;width:240px'><span style='overflow:hidden;text-overflow:ellipsis'>File</span><button>More</button></div>",
        ],
    },
    Case {
        rule: Rule::PageScroll,
        bad: "<header style='height:80px'>Bar</header><div style='height:100vh;overflow-y:auto'><p>Pane</p></div>",
        good: &[
            // A taller viewport absorbs overflow from a fixed-height frame.
            "<header style='height:80px'>Bar</header><div style='height:600px;overflow-y:auto'><p>Pane</p></div>",
            "<header style='height:80px'>Bar</header><div style='height:520px;overflow-y:auto'><p>Pane</p></div>",
            "<p>Guide</p><div style='height:500px;overflow:auto'>Example</div><p style='height:900px'>More text</p>",
        ],
    },
];

#[test]
fn every_rule_has_a_case() {
    let covered: BTreeSet<&str> = CASES.iter().map(|case| case.rule.id()).collect();
    assert_eq!(covered, RULES.iter().map(|rule| rule.id()).collect());
}

fn checker(only: &[Rule]) -> Checker<'_> {
    Checker {
        height: 600,
        dump: None,
        root: std::path::Path::new("."),
        dark: true,
        only,
        fonts: blitz_dom::FontContext::default(),
    }
}

#[test]
fn reports_the_escaping_box_once_not_its_labels() {
    for body in [
        "<div style='width:80px;overflow:hidden'><button style='display:flex;width:150px'>
        <span style='margin-left:90px'>Delete</span></button></div>",
        "<div style='height:30px;overflow:hidden'><button style='height:90px'>Edit</button></div>",
        "<div style='display:flex;width:1000px;justify-content:end'><span>Last</span></div>",
    ] {
        let hits = findings(&checker(&[Rule::TextSpill, Rule::BoxSpill]), body);
        assert_eq!(hits.len(), 1, "{body}");
        assert_eq!(hits[0].rule, "box-spill");
        assert_eq!(findings(&checker(&[Rule::TextSpill]), body).len(), 1);
    }
}

#[test]
fn reports_submit_inside_an_offscreen_clip_once() {
    let body = "<form style='height:120px;overflow:auto'><div style='height:180px'></div>
                <footer style='overflow:hidden'><button>Send</button></footer></form>";
    let hits = findings(&checker(&[Rule::BoxSpill]), body);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].text, "Send");
}

#[test]
fn checks_the_explicit_submit_owner() {
    let checker = checker(&[Rule::BoxSpill]);
    let check = |body| findings(&checker, body).len();
    assert_eq!(
        check(
            "<section style='height:120px;overflow:auto'>
             <form id=q style='height:180px'></form>
             <footer><button type=submit form=q>Send</button></footer></section>"
        ),
        1
    );
    for body in [
        "<form style='height:120px;overflow:auto'><div style='height:180px'></div>
         <button form=missing>Send</button></form>",
        "<section style='height:120px;overflow:auto'><div style='height:180px'></div>
         <button form=q>Send</button><form id=q style='height:60px'></form></section>",
    ] {
        assert_eq!(check(body), 0, "{body}");
    }
}

#[test]
fn distinguishes_a_truncating_subgrid_label_from_a_clipped_box() {
    let checker = checker(&[Rule::TextSpill]);
    let check = |sizing| {
        findings(&checker, &format!(
            "<style>section{{display:grid;grid-template-columns:subgrid}}</style>
             <main style='width:144px;overflow:hidden;display:grid;grid-template-columns:minmax(0,1fr)'>
             <section><section><div style='min-width:0'>
             <span style='display:inline-block;{sizing};white-space:nowrap;overflow:hidden;text-overflow:ellipsis'>folder/subfolder/with-a-very-long-name/image.png</span>
             </div></section></section></main>"
        ))
    };
    assert_eq!(check("width:310px").len(), 1);
    assert!(check("max-width:100%").is_empty());
}

#[test]
fn compares_labels_even_when_the_leading_icons_align() {
    let checker = checker(&[Rule::InsetMismatch]);
    let check = |gap, size, layout: &str| {
        findings(&checker, &format!(
            "<style>article,section{{display:flex;gap:8px}}svg{{width:14px;height:14px}}</style>
             <main><article class=row><svg></svg><span>Thought</span></article>
             <article class=row style='gap:{gap}px;{layout}'>
             <section style='display:grid;grid-template-columns:subgrid;grid-column:1/-1;gap:normal'>
             <span style='width:fit-content'><svg style='width:{size}px'></svg></span><div>Question<br>Answer</div>
             </section></article></main>"
        ))
    };
    for (gap, count) in [(8, 0), (12, 1)] {
        let rows = format!(
            "<style>article{{display:flex;gap:8px}}svg{{width:14px;height:14px}}</style>
             <main><article><svg></svg><span>Thought</span></article>
             <article style='gap:{gap}px'><svg></svg><span>Question</span></article></main>"
        );
        assert_eq!(findings(&checker, &rows).len(), count);
    }
    let grid = "display:grid;grid-template-columns:max-content 1fr";
    assert_eq!(check(12, 14, grid).len(), 1);
    assert!(check(8, 14, grid).is_empty());
    assert!(check(12, 20, grid).is_empty());
    assert!(check(12, 14, "display:block").is_empty());
}

#[test]
fn reports_the_icon_owner_without_counting_unavailable_labels() {
    let checker = checker(&[Rule::UnnamedAction]);
    for (body, owner) in [
        (
            "<a href='/' aria-label=' '><span><img width=16 height=16 alt=''></span></a>",
            "a",
        ),
        (
            "<div role=tab id=video aria-labelledby='video missing'><svg width=16 height=16></svg></div>",
            "div",
        ),
        (
            "<span role=button><b aria-hidden=true><svg width=16 height=16><title>Photos</title></svg></b></span>",
            "span",
        ),
        (
            "<div role=menuitem><button><svg width=16 height=16></svg><span style='visibility:hidden'>Photos</span></button></div>",
            "button",
        ),
    ] {
        let hits = findings(&checker, body);
        assert_eq!(hits.len(), 1, "{body}");
        assert_eq!(hits[0].element, owner);
    }
}

#[test]
fn compares_picker_labels_across_different_trigger_components() {
    let checker = checker(&[Rule::PeerSize]);
    let pickers = |size, icon| {
        let body = format!(
            "<style>div,button{{display:flex;align-items:center;gap:4px}}
             button{{height:32px;font-size:14px;background:none;border:none}}
             .profile{{font-size:{size}px}}</style>
             <div><button class=profile role=combobox aria-haspopup=listbox>
             <span style='position:absolute'>Profile:</span><span>juniper (juniper-quick)</span>
             <svg width=14 height=14></svg></button>
             <button class=model aria-haspopup=dialog><span><img width=14 height=14></span>
             <span>Sprout Quick Edition</span><span>medium</span>
             <span><svg width={icon} height={icon}></svg></span></button></div>"
        );
        findings(&checker, &body)
    };
    let hits = pickers(12, 14);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].element, "button.profile");
    assert!(hits[0].message.contains("12px"));
    assert!(hits[0].message.contains("14px"));
    let hits = pickers(14, 16);
    assert_eq!(hits.len(), 1);
    assert!(hits[0].message.contains("icon"));
    assert!(pickers(14, 14).is_empty());
}

#[test]
fn reports_the_mismatched_label_just_once() {
    let checker = checker(&[Rule::PeerSize]);
    for (position, label) in [(1, "Overview"), (2, "Details"), (3, "History")] {
        let body = format!(
            "<style>.tab{{display:flex;height:32px;font-size:14px}}
             .tab:nth-child({position}) span{{font-size:12px}}
             </style><div style='display:flex'>
             <button class=tab><span>Overview</span></button>
             <button class=tab><span>Details</span></button>
             <button class=tab><span>History</span></button></div>"
        );
        for width in ["auto", "100.4px"] {
            let hits = findings(
                &checker,
                &format!("<style>.tab{{width:{width}}}</style>{body}"),
            );
            assert_eq!(hits.len(), 1, "{width}");
            assert_eq!(hits[0].text, label, "{width}");
            assert_eq!(hits[0].count, 1);
        }
    }
}

#[test]
fn overlap_keeps_the_first_dom_example_when_boxes_move() {
    let checker = checker(&[Rule::TextOverlap]);
    let hits = findings(
        &checker,
        "<style>p{line-height:20px}</style>
         <p style='position:relative;top:21px'>First</p>
         <p>Second</p><p style='margin-top:-16px'>Third</p>",
    );
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].count, 3);
    assert_eq!(hits[0].text, "Second");
}

#[test]
fn reports_defects_and_ignores_near_misses() {
    let checker = checker(&[]);
    let mut wrong = vec![];
    for case in CASES {
        let id = case.rule.id();
        let found = |body| findings(&checker, body).iter().any(|hit| hit.rule == id);
        if !found(case.bad) {
            wrong.push(format!("{id} missed: {}", case.bad));
        }
        for good in case.good {
            if found(good) {
                wrong.push(format!("{id} false positive: {good}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn finds_text_placed_straight_in_a_flex_container() {
    let fonts = blitz_dom::FontContext::default();
    let html = "<button style='display:inline-flex'>Save</button>";
    let view = layout::render(html, &std::env::temp_dir(), (800, 600), true, &fonts);
    let button = view.page.els.iter().find(|el| el.tag == "button").unwrap();
    assert!(button.text_rect.is_some_and(|rect| !rect.is_empty()));
}

#[test]
fn moves_boxes_by_their_translation() {
    let fonts = blitz_dom::FontContext::default();
    let html = "<div style='position:fixed;left:50%;top:50%;translate:-50% -50%;width:200px;height:100px'><p>Dialog</p></div>";
    let view = layout::render(html, &std::env::temp_dir(), (800, 600), true, &fonts);
    let dialog = view.page.els.iter().find(|el| el.tag == "div").unwrap();
    assert_eq!((dialog.rect.x, dialog.rect.y), (300.0, 250.0));
    let text = view.page.els.iter().find_map(|el| el.text_rect).unwrap();
    assert_eq!(text.intersect(dialog.rect), Some(text));
}

#[test]
fn keyboard_focus_respects_modality_and_the_cascade() {
    let checker = checker(&[Rule::FocusBorder, Rule::BorderStack]);
    let css = r#"<style>
        .popup { background:#333; padding:16px; box-shadow:0 8px 20px #0008 }
        input { outline:1px none #aaa }
        :root[data-keyboard-focus] input:focus-visible { outline-style:solid }
        .popup input.clean:focus-visible { outline:none; background:#444 }
    </style>"#;
    let bad = format!("{css}<div class=popup style='border:1px solid #aaa'><input></div>");
    let hits = findings(&checker, &bad);
    assert!(hits.iter().any(|hit| hit.rule == "border-stack"));
    assert!(hits.iter().any(|hit| hit.rule == "focus-border"));
    let good = format!("{css}<div class=popup><input class=clean></div>");
    assert!(findings(&checker, &good).is_empty());
}

#[test]
fn keyboard_focus_preserves_escaped_classes_and_excludes_pointer_styles() {
    let checker = checker(&[Rule::FocusBorder]);
    let body = r#"<style>
        input { outline:none }
        input:focus:not(:focus-visible) { outline:2px solid red }
        @media (min-width:600px) {
            .field\:focus-visible:is(:focus-visible) { outline:1px solid blue }
        }
    </style><input class="pointer"><input class="field:focus-visible">"#;
    let hits = findings(&checker, body);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].element, "input.field:focus-visible");
}

#[test]
fn compares_sibling_controls_to_the_same_unfocused_wrapper() {
    let hits = findings(
        &checker(&[Rule::FocusBorder]),
        "<style>button:focus,input:focus{outline:none}
         div:focus-within{outline:1px solid red}</style>
         <div><button>Save</button><input></div>",
    );
    assert_eq!(hits.len(), 1);
    assert!(hits[0].element.starts_with("div"));
    assert_eq!(hits[0].count, 2);
}

#[test]
fn checks_focus_again_where_the_width_changes_it() {
    let fonts = blitz_dom::FontContext::default();
    let html = "<style>input:focus{outline:none}@media(max-width:600px){input:focus{outline:2px solid #88f}}</style><input style='width:200px;height:32px'>";
    let mut focused = Default::default();
    let found = [1280, 390].map(|width| {
        let mut view = layout::render(html, &std::env::temp_dir(), (width, 800), true, &fonts);
        crate::focus_borders(&mut view, &mut focused).len()
    });
    assert_eq!(found, [0, 1]);
}
