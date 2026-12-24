use pklab_wire::unicode::{is_digit, is_space, is_word};

fn munge(text: &str) -> Vec<char> {
    let mut out = Vec::with_capacity(text.len());
    let mut column = 0;
    for c in text.chars() {
        match c {
            '\t' => {
                let fill = 8 - column % 8;
                out.extend(std::iter::repeat_n(' ', fill));
                column += fill;
            }
            '\n' | '\r' => {
                out.push(' ');
                column = 0;
            }
            _ => {
                out.push(if matches!(c, '\x0b' | '\x0c') { ' ' } else { c });
                column += 1;
            }
        }
    }
    out
}

struct Words<'a>(&'a [char]);

impl Words<'_> {
    fn is(&self, at: Option<usize>, test: impl Fn(char) -> bool) -> bool {
        at.and_then(|at| self.0.get(at)).is_some_and(|&c| test(c))
    }

    fn letter(&self, at: Option<usize>) -> bool {
        self.is(at, |c| is_word(c) && !is_digit(c))
    }

    fn dash(&self, at: Option<usize>) -> bool {
        self.is(at, |c| c == '-')
    }

    fn long_dash(&self, at: usize) -> Option<usize> {
        let before = at.checked_sub(1);
        if !self.dash(Some(at)) || !self.is(before, |c| is_word(c) || "!\"'&.,?".contains(c)) {
            return None;
        }
        let run = self.0.iter().skip(at).take_while(|&&c| c == '-').count();
        (run >= 2 && self.is(Some(at + run), is_word)).then_some(at + run)
    }

    fn hyphen(&self, at: usize) -> bool {
        let back = |count| at.checked_sub(count);
        self.dash(Some(at))
            && self.letter(back(1))
            && (self.letter(back(2)) || self.dash(back(2)) && self.letter(back(3)))
            && self.letter(Some(at + 1))
            && (self.letter(Some(at + 2)) || self.dash(Some(at + 2)) && self.letter(Some(at + 3)))
    }

    fn end(&self, start: usize) -> usize {
        let space = |at| self.is(Some(at), |c| c == ' ');
        if space(start) {
            return start + self.0.iter().skip(start).take_while(|&&c| c == ' ').count();
        }
        if let Some(end) = self.long_dash(start) {
            return end;
        }
        let mut at = start + 1;
        while at < self.0.len() && !space(at) && self.long_dash(at).is_none() {
            if self.hyphen(at) {
                return at + 1;
            }
            at += 1;
        }
        at
    }
}

pub fn wrap(text: &str, width: usize) -> Vec<String> {
    let text = munge(text);
    let words = Words(&text);
    let mut chunks = Vec::new();
    let mut start = 0;
    while start < text.len() {
        let end = words.end(start);
        chunks.extend(text.get(start..end));
        start = end;
    }
    chunks.reverse();
    let blank = |chunk: &[char]| chunk.iter().all(|&c| is_space(c));
    let mut lines = Vec::new();
    while !chunks.is_empty() {
        if !lines.is_empty() {
            chunks.pop_if(|chunk| blank(chunk));
        }
        let mut line: Vec<&[char]> = Vec::new();
        let mut length = 0;
        while let Some(chunk) = chunks.pop_if(|chunk| length + chunk.len() <= width) {
            length += chunk.len();
            line.push(chunk);
        }
        if let Some(chunk) = chunks.pop_if(|chunk| chunk.len() > width) {
            let room = width - length;
            let shown = chunk.get(..room).unwrap_or(chunk);
            let hyphen = shown.iter().rposition(|&c| c == '-').unwrap_or(0);
            let split = hyphen > 0 && shown.iter().take(hyphen).any(|&c| c != '-');
            let (head, tail) = chunk.split_at(if split { hyphen + 1 } else { room });
            line.push(head);
            chunks.push(tail);
        }
        line.pop_if(|chunk| blank(chunk));
        if !line.is_empty() {
            lines.push(line.concat().into_iter().collect());
        }
    }
    lines
}
