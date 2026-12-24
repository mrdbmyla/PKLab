use pklab_coop::canvas::Rgb;
use pklab_coop::dialogue::{is_printable, Content, Dialogue, Request};
use pklab_coop::dialogue_draw::{draw, draw_dialogue, draw_lower, draw_upper, Drawing, Fonts};
use pklab_coop::partner::{Partner, Screen, Sprite};
use pklab_coop::plate::{
    battle_icon_frame, battle_icon_tiles, plate_color, render_plain_name, render_plate,
    small_color, small_name, trade_icon_frame, trade_icon_tiles, Look, Plates, Shape, NAME_COLOR,
};
use pklab_coop::runtime::{Input, Press, Runtime, Zone};
use pklab_coop::talk::{facing_partner, nearby_partners, yaw_vector, Edge, Friend, Pose};
use pklab_coop::text::{trim, wrap, Font, Lettering, Mask, Mode};
use pklab_coop::toast::{badge, bubble, Message, Toasts};
use pklab_coop::{textwrap, toast};
use pklab_wire::value::{loads, Dict, Value};
use proptest::prelude::*;
use sha2::{Digest, Sha256};
use std::collections::VecDeque;

const CLOSED: &str = "ferme";

#[derive(Default)]
struct Ruler;

impl Lettering for Ruler {
    fn length(&self, text: &str) -> f64 {
        text.chars()
            .map(|c| f64::from((c as u32 * 7) % 29 + 4) / 4.0)
            .sum()
    }

    fn mask(&self, _: &str, _: Mode, _: u8) -> Mask {
        Mask::default()
    }
}

fn blank() -> Fonts<Ruler> {
    Fonts {
        body: Ruler,
        small: Ruler,
        key: Ruler,
    }
}

fn golden() -> Dict {
    let path = std::env::var("PKLAB_TALK_GOLDEN")
        .unwrap_or_else(|_| format!("{}/tests/golden/coop_talk.json", env!("CARGO_MANIFEST_DIR")));
    let text = std::fs::read_to_string(path).unwrap();
    loads(&text).unwrap().as_dict().unwrap().clone()
}

fn items(value: &Value) -> &[Value] {
    value.as_list().unwrap()
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap()
}

fn int(value: &Value) -> i64 {
    value.as_int().unwrap()
}

fn float(value: &Value) -> f64 {
    match value {
        Value::Float(value) => *value,
        _ => int(value) as f64,
    }
}

fn friend(value: &Value) -> Friend {
    let pair = items(value);
    (text(&pair[0]).into(), text(&pair[1]).into())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn same(state: &str, wanted: &str) -> bool {
    state == wanted || hex(&Sha256::digest(state)[..6]) == wanted
}

fn screen_value(content: Option<&Content>) -> Value {
    let Some(content) = content else {
        return Value::Null;
    };
    Value::List(vec![
        content.title.clone().into(),
        content.subtitle.clone().into(),
        content.lines.clone().into(),
        content.rows.clone().into(),
        (content.selected as i64).into(),
        vec![content.pages.0, content.pages.1].into(),
    ])
}

fn sent(mut next: impl FnMut() -> Option<Request>) -> Value {
    let mut out = Vec::new();
    while let Some(request) = next() {
        out.push(Value::List(vec![
            (request.id as i64).into(),
            request.kind.into(),
            request.peer.into(),
            request.data.into(),
        ]));
    }
    Value::List(out)
}

fn outcome(good: &Value, value: &Value) -> Result<Value, String> {
    if good.is_true() {
        Ok(value.clone())
    } else {
        Err(text(value).to_string())
    }
}

fn act(menu: &mut Dialogue, op: &[Value]) {
    match text(&op[0]) {
        "open" => {
            menu.may_lock = op[5].is_true();
            menu.may_chat = op[6].is_true();
            let friend = (text(&op[1]).into(), text(&op[2]).into());
            menu.open(friend, op[3].as_dict().cloned(), op[4].is_true());
        }
        "choose" => menu.choose(op[1].as_int().map(|row| row as usize)),
        "scroll" => menu.scroll(int(&op[1]) as isize),
        "back" => menu.back(),
        "type" => {
            for letter in &op[1..] {
                menu.type_character(text(letter).chars().next().unwrap());
            }
        }
        "money" => menu.adjust_money(int(&op[1])),
        "answer" => menu.answer(int(&op[1]) as u64, outcome(&op[2], &op[3])),
        "tick" => {
            let around: Vec<_> = items(&op[2]).iter().map(friend).collect();
            menu.tick(float(&op[1]), &around);
        }
        "close" => menu.close(),
        other => unreachable!("{other}"),
    }
}

#[test]
fn dialogue_replays_python() {
    let golden = golden();
    let mut steps = 0;
    for (index, run) in items(golden.get("menus")).iter().enumerate() {
        let mut menu = Dialogue::new();
        for (step, pair) in items(run).iter().enumerate() {
            let pair = items(pair);
            act(&mut menu, items(&pair[0]));
            let screen = screen_value(menu.screen());
            let requests = sent(|| menu.take_request());
            let state = Value::List(vec![
                screen,
                requests,
                menu.active().is_some().into(),
                menu.draft().into(),
            ])
            .dumps_compact();
            let wanted = text(&pair[1]);
            if wanted != CLOSED {
                assert!(
                    same(&state, wanted),
                    "suite {index} pas {step}\n{:?}\n{state}\n{wanted}",
                    pair[0]
                );
            }
            steps += 1;
        }
    }
    println!("dialogue : {steps} actions sans ecart");
}

fn pose(value: &Value) -> Option<Pose> {
    let found = value.as_dict()?;
    Some(Pose {
        zone: int(found.get("zone")),
        x: int(found.get("x")),
        z: int(found.get("z")),
        height: int(found.get("height")),
        facing: int(found.get("facing")) as u8,
        battle: found.get("battle").is_true(),
    })
}

fn poses(value: &Value) -> Vec<(String, Option<Pose>)> {
    let pair = |found: &Value| (text(&items(found)[0]).into(), pose(&items(found)[1]));
    items(value).iter().map(pair).collect()
}

fn press(value: &Value) -> Press {
    let found = items(value);
    let peer = || text(&found[1]).to_string();
    match text(&found[0]) {
        "choose" => Press::Choose(int(&found[1]) as usize),
        "previous" => Press::Previous,
        "next" => Press::Next,
        "message" => Press::Message(peer()),
        "partner" => Press::Partner(peer()),
        _ => Press::Reply(peer()),
    }
}

#[test]
fn runtime_replays_python() {
    let golden = golden();
    let mut steps = 0;
    let mut wrong = Vec::new();
    for (index, run) in items(golden.get("runs")).iter().enumerate() {
        let run = items(run);
        let mut runtime = Runtime::new(run[0].is_true());
        for (step, pair) in items(&run[1]).iter().enumerate() {
            let pair = items(pair);
            let op = pair[0].as_dict().unwrap();
            for answer in items(op.get("answers")) {
                let answer = items(answer);
                runtime.answer(int(&answer[0]) as u64, outcome(&answer[1], &answer[2]));
            }
            runtime.menu.may_lock = op.get("lock").is_true();
            runtime.menu.may_chat = op.get("chat").is_true();
            for found in items(op.get("presses")) {
                runtime.press(press(found));
            }
            let typed: Vec<char> = items(op.get("typed"))
                .iter()
                .filter_map(|c| text(c).chars().next())
                .collect();
            let friends: Vec<_> = items(op.get("friends")).iter().map(friend).collect();
            let unread: Vec<_> = items(op.get("unread"))
                .iter()
                .map(|found| (text(&items(found)[0]).to_string(), int(&items(found)[1])))
                .collect();
            let (local, peers) = (pose(op.get("local")), poses(op.get("peers")));
            let output = runtime.step(&Input {
                now: float(op.get("now")),
                visible: op.get("visible").is_true(),
                focused: op.get("focused").is_true(),
                in_battle: op.get("battle").is_true(),
                may_lock: op.get("lock").is_true(),
                may_chat: op.get("chat").is_true(),
                keyboard: int(op.get("keyboard")) as u8,
                pad: int(op.get("pad")) as u8,
                game_a: op.get("game").is_true(),
                click: None,
                typed: &typed,
                local: local.as_ref(),
                peers: &peers,
                friends: &friends,
                inbox_at: float(op.get("at")),
                unread: &unread,
            });
            let notice = output.notice.map(|(peer, label)| vec![peer, label]);
            let mut state = vec![
                screen_value(output.screen),
                output.writing.into(),
                output.locked.into(),
                output.watch.into(),
                notice.into(),
            ];
            state.push(sent(|| runtime.take_request()));
            let state = Value::List(state).dumps_compact();
            let wanted = text(&pair[1]);
            if wanted != CLOSED && !same(&state, wanted) {
                wrong.push(format!("suite {index} pas {step}\n{state}"));
                break;
            }
            steps += 1;
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    println!("deroulement : {steps} pas sans ecart");
}

#[test]
fn neighbours_match_python() {
    let golden = golden();
    for case in items(golden.get("neighbours")) {
        let case = items(case);
        let friends: Vec<_> = items(&case[2]).iter().map(friend).collect();
        let wanted: Vec<_> = items(&case[4]).iter().map(friend).collect();
        let local = pose(&case[0]);
        let found = nearby_partners(
            local.as_ref(),
            &poses(&case[1]),
            &friends,
            case[3].is_true(),
        );
        assert_eq!(found, wanted, "{case:?}");
    }
    for case in items(golden.get("faced")) {
        let case = items(case);
        let pair = |value: &Value| {
            let found = value.as_list()?;
            Some((float(&found[0]), float(&found[1])))
        };
        let partners: Vec<_> = items(&case[2])
            .iter()
            .map(|found| {
                let found = found.as_dict().unwrap();
                let (x, y) = (found.get("x").as_int(), found.get("y").as_int());
                Partner {
                    peer: text(found.get("peer")).into(),
                    here: found.get("here").is_true(),
                    battle: found.get("battle").is_true(),
                    at: x.zip(y).map(|(x, y)| (x as i32, y as i32)),
                    ..Partner::default()
                }
            })
            .collect();
        let (reach, close) = (float(&case[3]), float(&case[4]));
        let found = facing_partner(pair(&case[0]), pair(&case[1]), &partners, reach, close);
        assert_eq!(found, case[5].as_str(), "{case:?}");
    }
    assert_eq!(yaw_vector(0.0), (0.0, 1.0));
    let mut edge = Edge::default();
    let pressed = [true, true, false, true].map(|down| edge.press(down));
    assert_eq!(pressed, [true, false, false, true]);
}

fn strings(value: &Value) -> Vec<String> {
    items(value).iter().map(|v| text(v).to_string()).collect()
}

#[test]
fn text_layout_matches_python() {
    let golden = golden();
    for case in items(golden.get("layouts")) {
        let case = items(case);
        let (body, width) = (text(&case[0]), float(&case[1]));
        assert_eq!(trim(body, width, &Ruler), text(&case[2]), "{case:?}");
        assert_eq!(wrap(body, width, &Ruler), strings(&case[3]), "{case:?}");
    }
    for case in items(golden.get("paragraphs")) {
        let case = items(case);
        assert_eq!(
            textwrap::wrap(text(&case[0]), 36),
            strings(&case[1]),
            "{case:?}"
        );
    }
    let ranges = items(golden.get("printable"));
    let mut wrong = Vec::new();
    for (at, range) in ranges.iter().enumerate() {
        let (start, kind) = (int(&items(range)[0]), int(&items(range)[1]));
        let end = ranges
            .get(at + 1)
            .map_or(0x110000, |next| int(&items(next)[0]));
        let letters = (start..end).filter_map(|point| char::from_u32(point as u32));
        if kind != 2 {
            wrong.extend(letters.filter(|&c| is_printable(c) != (kind == 1)));
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

fn content(value: &Value) -> Content {
    let found = items(value);
    let pages = items(&found[5]);
    Content {
        title: text(&found[0]).into(),
        subtitle: text(&found[1]).into(),
        lines: strings(&found[2]),
        rows: strings(&found[3]),
        selected: int(&found[4]) as usize,
        pages: (pages[0].is_true(), pages[1].is_true()),
    }
}

fn keyed(sprite: &Sprite) -> String {
    let mut bytes = Vec::new();
    for [r, g, b, a] in &sprite.pixels {
        bytes.extend(if *a == 0 { [255, 0, 255] } else { [*r, *g, *b] });
    }
    hex(&Sha256::digest(bytes))
}

fn area(value: &Value) -> [i32; 4] {
    let found = items(value);
    [0, 1, 2, 3].map(|at| int(&found[at]) as i32)
}

fn zones(value: &Value) -> Vec<Zone> {
    let zone = |found: &Value| Zone {
        area: area(found),
        press: match &items(found)[4] {
            Value::Int(row) => Press::Choose(*row as usize),
            name if name.equals_str("previous") => Press::Previous,
            _ => Press::Next,
        },
    };
    items(value).iter().map(zone).collect()
}

#[test]
fn drawings_match_python_without_glyphs() {
    let golden = golden();
    for case in items(golden.get("drawings")) {
        let case = items(case);
        let found = content(&case[0]);
        let (whole, _) = draw_dialogue(&found, (256, 192), &blank());
        assert_eq!(whole.zones, zones(&case[2]), "{found:?}");
        assert_eq!(keyed(&whole.sprite), text(&case[1]), "{found:?}");
        let (upper, field) = draw_upper(&found, &blank());
        assert_eq!(field, area(&case[4]));
        assert_eq!(keyed(&upper), text(&case[3]), "{found:?}");
        let Drawing { sprite, zones: hit } = draw_lower(&found, &blank());
        assert_eq!(hit, zones(&case[6]));
        assert_eq!(keyed(&sprite), text(&case[5]), "{found:?}");
    }
}

fn tiles(value: &Value) -> Vec<([i32; 4], Rgb)> {
    let tile = |found: &Value| {
        let color = items(&items(found)[1]);
        let color = [0, 1, 2].map(|at| int(&color[at]) as u8);
        (area(&items(found)[0]), color)
    };
    items(value).iter().map(tile).collect()
}

fn raw(sprite: &Sprite) -> String {
    hex(&Sha256::digest(sprite.pixels.concat()))
}

#[test]
fn icons_and_plates_match_python() {
    let golden = golden();
    for (frame, wanted) in (0..).zip(items(golden.get("tiles"))) {
        assert_eq!(trade_icon_tiles(frame), tiles(wanted));
    }
    for (frame, wanted) in (0..).zip(items(golden.get("battle"))) {
        assert_eq!(battle_icon_tiles(frame), tiles(wanted), "{frame}");
    }
    for case in items(golden.get("frames")) {
        let case = items(case);
        let now = float(&case[0]);
        let frames = (trade_icon_frame(now), battle_icon_frame(now));
        assert_eq!(frames, (int(&case[1]) as u8, int(&case[2]) as u8));
    }
    for case in items(golden.get("plates")) {
        let case = items(case);
        let look = Look {
            cap: int(&case[0]) as u8,
            facing: int(&case[1]) as u8,
            trade: case[3].as_int().map(|frame| frame as u8),
            battle: case[4].as_int().map(|frame| frame as u8),
            ..Look::default()
        };
        let unit = int(&case[2]) as i32;
        let height = int(&case[6]) as i32;
        let shape = Shape {
            width: int(&case[5]) as i32,
            height,
            unit,
            badge: height - 6 * unit,
            gap: 3 * unit,
        };
        assert_eq!(
            raw(&render_plate(&look, shape, None)),
            text(&case[7]),
            "{case:?}"
        );
    }
    assert_eq!(plate_color(Some("#ff00ff")), [254, 0, 255]);
    assert_eq!(small_color(Some("#ff00ff")), [255, 0, 255]);
    assert_eq!(small_color(Some("#12 34 ")), [0x12, 0x34, 255]);
    assert_eq!(plate_color(Some("#12 34 ")), NAME_COLOR);
    assert_eq!(plate_color(Some("78c85a")), NAME_COLOR);
}

fn fonts() -> Option<(Font, Font)> {
    let read = |path: &str| std::fs::read(path).ok();
    let jersey = read("C:/pkmn/data/fonts/Jersey10-Regular.ttf");
    let tahoma = read("C:/Windows/Fonts/tahoma.ttf");
    let Some((jersey, tahoma)) = jersey.zip(tahoma) else {
        println!("polices absentes : essai saute");
        return None;
    };
    Some((
        Font::new(&[&jersey], 18).unwrap(),
        Font::new(&[&tahoma], 11).unwrap(),
    ))
}

#[test]
fn symbols_are_drawn_with_a_second_font() {
    let read = |name: &str| std::fs::read(format!("C:/Windows/Fonts/{name}")).ok();
    let Some((tahoma, symbols)) = read("tahoma.ttf").zip(read("seguisym.ttf")) else {
        println!("polices absentes : essai saute");
        return;
    };
    assert!(!Font::new(&[&tahoma], 11).unwrap().covers("✦"));
    let font = Font::new(&[&tahoma, &symbols], 11).unwrap();
    assert!(font.covers("Évoli ✦ abc▏"));
    for text in ["✦", "▏"] {
        let mask = font.mask(text, Mode::Mono, 0);
        assert!(mask.pixels.iter().any(|pixel| *pixel > 0), "{text}");
    }
}

#[test]
fn places_match_python() {
    let Some((jersey, tahoma)) = fonts() else {
        return;
    };
    let golden = golden();
    let mut plates = Plates::new(jersey, tahoma, 2);
    for case in items(golden.get("places")) {
        let case = items(case);
        let look = Look {
            color: NAME_COLOR,
            cap: int(&case[5]) as u8,
            facing: int(&case[6]) as u8,
            trade: case[7].as_int().map(|frame| frame as u8),
            battle: case[8].as_int().map(|frame| frame as u8),
            ..Look::default()
        };
        let spot = (float(&case[2]), float(&case[3]));
        let size = (float(&case[0]), float(&case[1]));
        let found = plates.place(text(&case[4]), &look, spot, size, case[9].is_true());
        let found = found.map(|found| {
            let (width, height) = (found.sprite.width as i32, found.sprite.height as i32);
            [found.x, found.y, width, height]
        });
        let wanted = case[10].as_list().map(|_| area(&case[10]));
        assert_eq!(found, wanted, "{case:?}");
    }
}

fn gaps(sprite: &Sprite, wanted: &str) -> (usize, u8) {
    let bytes = sprite.pixels.concat();
    let wanted: Vec<_> = (0..wanted.len() / 2)
        .map(|at| u8::from_str_radix(&wanted[2 * at..2 * at + 2], 16).unwrap())
        .collect();
    assert_eq!(bytes.len(), wanted.len());
    let mut found = (0, 0);
    for (ours, theirs) in bytes.chunks(4).zip(wanted.chunks(4)) {
        let gap = (0..4)
            .map(|at| ours[at].abs_diff(theirs[at]))
            .max()
            .unwrap();
        found = (found.0 + usize::from(gap > 2), found.1.max(gap));
    }
    found
}

#[test]
fn names_match_python() {
    let Some((jersey, tahoma)) = fonts() else {
        return;
    };
    let golden = golden();
    for case in items(golden.get("names")) {
        let case = items(case);
        let (name, color) = (text(&case[0]), items(&case[1]));
        let color = [0, 1, 2].map(|at| int(&color[at]) as u8);
        let widest = case[2].as_int().map(|widest| widest as i32);
        let smooth = render_plain_name(name, color, &jersey, 2, widest);
        let small = small_name(name, color, &tahoma);
        assert_eq!(smooth.width as i64, int(&case[3]), "{name}");
        assert_eq!(smooth.height as i64, int(&case[4]), "{name}");
        let total = smooth.pixels.len();
        println!("{name} : {:?} sur {total}", gaps(&smooth, text(&case[5])));
        let shape = (small.width as i64, small.height as i64);
        if shape == (int(&case[6]), int(&case[7])) {
            println!(
                "  petit : {:?} sur {}",
                gaps(&small, text(&case[8])),
                small.pixels.len()
            );
        } else {
            println!(
                "  petit : taille {shape:?} contre {:?} {:?}",
                case[6], case[7]
            );
        }
        assert_eq!(smooth.pixels[0][3], 0);
        assert_eq!(smooth.pixels[total - 1][3], 0);
        let [r, g, b] = color;
        assert!(smooth.pixels.contains(&[r, g, b, 255]));
        assert!(smooth.pixels.contains(&[28, 32, 46, 255]));
        assert!(smooth.pixels.iter().any(|p| p[3] > 0 && p[3] < 255));
    }
    let long = render_plain_name(&"W".repeat(24), NAME_COLOR, &jersey, 2, Some(120));
    assert!((81..=120).contains(&long.width));
    let height = |name| render_plain_name(name, NAME_COLOR, &jersey, 2, None).height;
    assert_eq!(height("gj"), height("ÉÀ"));
    assert!(jersey.covers("Éva") && !jersey.covers("東京"));
}

type Painter = fn(&mut Sprite, [i32; 4]);

#[test]
fn boxes_match_windows() {
    let golden = golden();
    let painters: [(&str, Painter); 2] = [("boxes", bubble), ("badges", badge)];
    for (name, paint) in painters {
        for case in items(golden.get(name)) {
            let case = items(case);
            let (width, height) = (int(&case[0]) as i32, int(&case[1]) as i32);
            let mut sprite = Sprite::new(width as usize, height as usize);
            paint(&mut sprite, [0, 0, width, height]);
            assert_eq!(keyed(&sprite), text(&case[2]), "{name} {width}x{height}");
        }
    }
}

#[test]
fn fonts_can_be_loaded_on_another_thread() {
    fn movable<T: Send>() {}
    movable::<Fonts<Font>>();
}

fn said(peer: &str, body: &str) -> Message {
    Message {
        peer: peer.into(),
        nickname: peer.to_uppercase(),
        body: body.into(),
    }
}

#[test]
fn toasts_keep_the_latest_message_of_each_friend() {
    let mut toasts = Toasts::new(Ruler, 4.0);
    let mut notices = VecDeque::from([said("a", "un"), said("b", "deux"), said("a", " trois  x ")]);
    toasts.feed(10.0, Some(&mut notices));
    let shown = |toasts: &Toasts<Ruler>| {
        let bodies = toasts.latest().map(|m| m.body.clone());
        bodies.collect::<Vec<_>>()
    };
    assert_eq!(shown(&toasts), ["trois x", "deux"]);
    toasts.feed(13.9, Some(&mut VecDeque::new()));
    assert_eq!(toasts.latest().count(), 2);
    toasts.feed(14.0, Some(&mut VecDeque::new()));
    assert_eq!(toasts.latest().count(), 0);
    toasts.feed(15.0, Some(&mut VecDeque::from([said("a", "un")])));
    toasts.feed(15.1, None);
    assert_eq!(toasts.latest().count(), 0);
}

#[test]
fn toast_rows_answer_the_right_friend() {
    for size in [(160, 144), (240, 160), (256, 192), (768, 576)] {
        let messages = [said("a", "un"), said("b", "deux"), said("c", "trois")];
        let found = toast::draw_bubbles(&messages, size, (true, true), &Ruler).unwrap();
        let peers: Vec<_> = found.zones.iter().map(|zone| zone.press.clone()).collect();
        assert_eq!(peers[0], Press::Reply("battle_group".into()));
        assert_eq!(peers[1], Press::Reply("a".into()));
        for zone in &found.zones {
            let [x0, y0, x1, y1] = zone.area;
            assert!(x0 >= 0 && y0 >= 0 && x1 <= size.0 && y1 <= size.1);
        }
    }
}

fn ami(peer: &str) -> Friend {
    (peer.into(), peer.to_uppercase())
}

fn offered(peer: &str) -> Dict {
    let gift = Dict::new().with("kind", "money").with("name", "5 ₽");
    Dict::new()
        .with("phase", "open")
        .with("me", "moi")
        .with("offers", Dict::new().with(peer, gift))
        .with("ready", Vec::<Value>::new())
        .with("revision", 7)
}

fn answered(menu: &mut Dialogue, now: f64, around: &[Friend]) -> Vec<(&'static str, String)> {
    let mut sent = Vec::new();
    for turn in 0..4 {
        while let Some(request) = menu.take_request() {
            if request.kind != "state" && request.kind != "chat_state" {
                sent.push((request.kind, request.peer.clone().unwrap_or_default()));
            }
            menu.answer(request.id, Ok(Value::Dict(Dict::new())));
        }
        menu.tick(now + f64::from(turn), around);
    }
    sent
}

fn talking() -> Dialogue {
    let mut menu = Dialogue::new();
    menu.may_lock = true;
    menu.may_chat = true;
    menu
}

#[test]
fn a_closed_dialogue_sends_nothing() {
    let around = [ami("a"), ami("b")];
    let mut sent = Vec::new();
    for (trade, chat) in [(None, false), (Some(offered("a")), false), (None, true)] {
        for row in 0..4 {
            for next in [
                None,
                Some(("b", false)),
                Some(("b", true)),
                Some(("a", false)),
            ] {
                let mut menu = talking();
                menu.open(ami("a"), trade.clone(), chat);
                if chat {
                    menu.choose(Some(0));
                }
                menu.screen();
                menu.close();
                menu.tick(1.0, &around);
                menu.choose(Some(row));
                menu.choose(None);
                if let Some((peer, chat)) = next {
                    assert!(menu.open(ami(peer), None, chat));
                }
                sent.extend(answered(&mut menu, 2.0, &around));
            }
        }
    }
    assert!(
        sent.is_empty(),
        "{} demandes parties : {sent:?}",
        sent.len()
    );
}

#[test]
fn a_late_answer_changes_nothing() {
    let around = [ami("a"), ami("b")];
    let late = || Ok(Value::Dict(Dict::new().with("trade", offered("a"))));
    for next in [None, Some("b"), Some("a")] {
        let mut menu = talking();
        menu.open(ami("a"), None, false);
        menu.choose(Some(0));
        let request = menu.take_request().unwrap();
        assert_eq!(
            (request.kind, request.peer.as_deref()),
            ("begin", Some("a"))
        );
        menu.close();
        if let Some(peer) = next {
            menu.open(ami(peer), None, false);
        }
        let before = menu.screen().cloned();
        menu.answer(request.id, late());
        menu.tick(1.0, &[]);
        assert_eq!(menu.screen().cloned(), before);
        assert!(answered(&mut menu, 2.0, &around).is_empty());
    }
}

#[test]
fn a_double_press_sends_once() {
    let around = [ami("a")];
    for busy in [false, true] {
        let mut menu = talking();
        menu.open(ami("a"), Some(offered("a")), false);
        if busy {
            menu.tick(1.0, &around);
        }
        menu.choose(Some(1));
        menu.choose(Some(1));
        assert_eq!(answered(&mut menu, 2.0, &around), [("prepare", "a".into())]);
    }
}

fn any_json() -> impl Strategy<Value = Value> {
    let keys = prop::sample::select(vec![
        "trade",
        "offers",
        "me",
        "phase",
        "ready",
        "inviter",
        "name",
        "kind",
        "count",
        "money",
        "items",
        "pokemon",
        "slot",
        "messages",
        "nickname",
        "body",
        "evolution",
        "revision",
        "ami",
        "shiny",
        "liveApplied",
        "item",
    ]);
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::from),
        any::<i64>().prop_map(Value::from),
        any::<f64>().prop_map(Value::from),
        Just(Value::Big("-99999999999999999999999".into())),
        prop::sample::select(vec![
            "open", "ami", "moi", "item", "money", "p:1", "b:2", "done"
        ])
        .prop_map(Value::from),
        any::<String>().prop_map(Value::from),
        prop::collection::vec(0xd700u32..0xe100, 0..4).prop_map(Value::Odd),
    ];
    leaf.prop_recursive(4, 40, 8, move |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..5).prop_map(Value::List),
            prop::collection::vec((keys.clone(), inner), 0..8).prop_map(|entries| {
                let mut dict = Dict::new();
                for (key, value) in entries {
                    dict.set(key, value);
                }
                Value::Dict(dict)
            }),
        ]
    })
}

fn shaped() -> impl Strategy<Value = Value> {
    (any_json(), any_json(), any_json(), any_json()).prop_map(|(a, b, c, d)| {
        let offers = Dict::new().with("ami", a.clone()).with("moi", b.clone());
        let trade = Dict::new()
            .with("phase", "open")
            .with("me", "moi")
            .with("offers", offers)
            .with("ready", c.clone())
            .with("evolution", d.clone());
        let goods = vec![
            Value::Dict(Dict::new().with("slot", "p:1").with("name", a)),
            b,
        ];
        Value::Dict(
            Dict::new()
                .with("trade", trade)
                .with(
                    "messages",
                    vec![Dict::new().with("body", c.clone()), Dict::new()],
                )
                .with("items", goods.clone())
                .with("pokemon", goods)
                .with("money", d),
        )
    })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 400, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn hostile_answers_never_crash(
        answers in prop::collection::vec(prop_oneof![any_json(), shaped()], 1..12),
        moves in prop::collection::vec((0usize..7, 0usize..9, any::<char>()), 1..80),
        name in any::<String>(),
        chat in any::<bool>(),
    ) {
        let mut menu = Dialogue::new();
        menu.may_lock = true;
        menu.may_chat = true;
        let friend = ("ami".to_string(), name);
        menu.open(friend.clone(), None, chat);
        let mut answers = answers.into_iter().cycle();
        let mut now = 0.0;
        for (action, row, letter) in moves {
            match action {
                0..=2 => menu.choose(Some(row)),
                3 => menu.scroll(row as isize - 4),
                4 => menu.type_character(letter),
                5 => { menu.nudge(row as i64 - 4); }
                _ if row == 0 => menu.back(),
                _ => { menu.open(friend.clone(), None, chat); }
            }
            now += 0.4;
            menu.tick(now, std::slice::from_ref(&friend));
            while let Some(request) = menu.take_request() {
                menu.answer(request.id, Ok(answers.next().unwrap()));
            }
            menu.tick(now, std::slice::from_ref(&friend));
            if let Some(content) = menu.screen() {
                prop_assert!(content.rows.len() <= 4);
                draw(content, (160, 144), &blank());
            }
        }
    }

    #[test]
    fn requests_only_go_to_the_open_partner(
        moves in prop::collection::vec((0usize..10, 0usize..5), 1..120),
    ) {
        let around = [ami("a"), ami("b")];
        let mut menu = talking();
        let mut waiting = VecDeque::new();
        let mut pressed = None;
        let mut now = 0.0;
        for (action, row) in moves {
            let before = menu.active().map(|(peer, _)| peer.clone());
            let peer = if row % 2 == 0 { "a" } else { "b" };
            match action {
                0 => { menu.open(ami(peer), None, row > 2); }
                1 => { menu.open(ami(peer), Some(offered(peer)), false); }
                2..=5 => menu.choose(Some(row)),
                6 => menu.close(),
                7 => menu.back(),
                8 => if let Some(id) = waiting.pop_front() {
                    let trade = Dict::new().with("trade", offered(peer));
                    menu.answer(id, Ok(Value::Dict(trade)));
                },
                _ => {
                    now += 0.7;
                    menu.tick(now, &around);
                }
            }
            if (2..=5).contains(&action) && before.is_some() {
                pressed = before.clone();
            }
            menu.screen();
            while let Some(request) = menu.take_request() {
                if !matches!(request.kind, "state" | "chat_state") {
                    prop_assert!(pressed.is_some());
                    prop_assert_eq!(&request.peer, &pressed);
                }
                waiting.push_back(request.id);
            }
            if menu.active().map(|(peer, _)| peer) != before.as_ref() {
                pressed = None;
            }
        }
    }

    #[test]
    fn hostile_text_and_sizes_never_crash(
        body in any::<String>(),
        rows in prop::collection::vec(any::<String>(), 0..5),
        width in 0i32..300,
        height in 0i32..400,
        x in any::<i32>(),
        y in any::<i32>(),
    ) {
        let content = Content {
            title: body.clone(),
            subtitle: body.clone(),
            lines: vec![body.clone(); 3],
            rows,
            selected: 1,
            pages: (true, true),
        };
        let drawing = draw(&content, (width, height), &blank());
        prop_assert_eq!(drawing.sprite.pixels.len(), (width * height) as usize);
        let mut runtime = Runtime::new(true);
        runtime.zones = drawing.zones;
        runtime.press_at(x, y);
        runtime.press_at(x % 300, y % 400);
        textwrap::wrap(&body, 36);
        let mut pixels = vec![0; (width * height) as usize];
        let mut screen = Screen {
            width: width as usize,
            height: height as usize,
            pixels: &mut pixels,
        };
        let mut toasts = Toasts::new(Ruler, 4.0);
        toasts.feed(0.0, Some(&mut VecDeque::from([said("a", &body), said("b", &body)])));
        toasts.show(&mut screen, true, true);
        plate_color(Some(&body));
        small_color(Some(&format!("#{body}")));
    }
}
