//! reads xml people wrote. just what android's files need: no dtd, so nothing in there can blow up or point at other files
use crate::smali::Res;

#[derive(Debug, Clone, PartialEq)]
pub struct Tag {
    /// the address its short name stands for, or nothing
    pub uri: String,
    pub name: String,
    /// (address, name, value)
    pub attrs: Vec<(String, String, String)>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    Open(Tag),
    Text(String),
    Close,
}

pub struct Doc {
    pub nodes: Vec<Node>,
    /// which line every one of them is on
    pub lines: Vec<u32>,
    /// (short name, address)
    pub spaces: Vec<(String, String)>,
}

impl Doc {
    fn add(&mut self, n: Node, line: u32) {
        if let (Node::Text(t), Some(Node::Text(x))) = (&n, self.nodes.last_mut()) {
            return x.push_str(t);
        }
        self.nodes.push(n);
        self.lines.push(line);
    }
}

struct Reader<'a> {
    s: &'a str,
    at: usize,
}

impl<'a> Reader<'a> {
    fn rest(&self) -> &'a str {
        &self.s[self.at..]
    }

    /// up to there, and past it
    fn until(&mut self, end: &str) -> Res<&'a str> {
        let r = self.rest();
        let n = r.find(end).ok_or(format!("there's no {end} after this"))?;
        self.at += n + end.len();
        Ok(&r[..n])
    }

    fn space(&mut self) -> bool {
        let n = self.rest().len() - self.rest().trim_start_matches([' ', '\t', '\r', '\n']).len();
        self.at += n;
        n > 0
    }

    fn eat(&mut self, what: &str) -> bool {
        let yes = self.rest().starts_with(what);
        self.at += if yes { what.len() } else { 0 };
        yes
    }

    fn name(&mut self) -> Res<&'a str> {
        let r = self.rest();
        let n = r.find(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '.' | '-' | ':' | '$'))).unwrap_or(r.len());
        self.at += n;
        if n == 0 { Err("there has to be a name here".into()) } else { Ok(&r[..n]) }
    }
}

/// &amp; and friends
fn decode(s: &str) -> Res<String> {
    let s = s.replace("\r\n", "\n");
    let mut parts = s.split('&');
    let mut out = parts.next().unwrap_or("").to_string();
    for p in parts {
        let (e, rest) = p.split_once(';').ok_or("a & on its own has to be &amp;")?;
        let number = |n: &str, base| u32::from_str_radix(n, base).ok().and_then(char::from_u32);
        out.push(match e {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            _ => e.strip_prefix("#x").and_then(|n| number(n, 16)).or_else(|| e.strip_prefix('#').and_then(|n| number(n, 10))).ok_or(format!("&{e}; doesn't mean anything here"))?,
        });
        out.push_str(rest);
    }
    Ok(out)
}

pub fn read(s: &str) -> Res<Doc> {
    let mut r = Reader { s: s.strip_prefix('\u{feff}').unwrap_or(s), at: 0 };
    let (mut line, mut seen) = (1, 0);
    let mut d = Doc { nodes: vec![], lines: vec![], spaces: vec![] };
    // names of the open tags, and how many of the short names below were there before each
    let (mut open, mut known): (Vec<(&str, usize)>, Vec<(String, String)>) = (vec![], vec![("xml".into(), "http://www.w3.org/XML/1998/namespace".into())]);
    let mut done = false;
    loop {
        line += r.s[seen..r.at].matches('\n').count() as u32;
        seen = r.at;
        let step = one(&mut r, &mut d, line, &mut open, &mut known, &mut done);
        if !step.map_err(|e| format!("line {line}: {e}"))? {
            return Ok(d);
        }
    }
}

fn one<'a>(r: &mut Reader<'a>, d: &mut Doc, line: u32, open: &mut Vec<(&'a str, usize)>, known: &mut Vec<(String, String)>, done: &mut bool) -> Res<bool> {
    if r.rest().is_empty() {
        return match open.last() {
            Some((n, _)) => Err(format!("<{n}> never gets closed")),
            None if !*done => Err("there's nothing in it".into()),
            None => Ok(false),
        };
    }
    if r.eat("<!--") {
        r.until("-->")?;
    } else if r.eat("<?") {
        r.until("?>")?;
    } else if r.eat("<![CDATA[") {
        let t = r.until("]]>")?.replace("\r\n", "\n");
        if open.is_empty() {
            return Err("there's text outside of everything".into());
        }
        d.add(Node::Text(t), line);
    } else if r.eat("<!") {
        return Err("unmeta doesn't read <! things besides comments".into());
    } else if r.eat("</") {
        let n = r.name()?;
        r.space();
        if !r.eat(">") {
            return Err(format!("</{n} needs a > behind it"));
        }
        match open.pop() {
            Some((o, had)) if o == n => known.truncate(had),
            Some((o, _)) => return Err(format!("</{n}> closes <{o}>, that's not the same")),
            None => return Err(format!("</{n}> closes nothing")),
        }
        d.add(Node::Close, line);
        *done = open.is_empty();
    } else if r.eat("<") {
        if *done {
            return Err("there's a second one behind the end".into());
        }
        let n = r.name()?;
        let (mut raw, had) = (vec![], known.len());
        let closed = loop {
            let gap = r.space();
            if r.eat("/>") {
                break true;
            }
            if r.eat(">") {
                break false;
            }
            if !gap {
                return Err(format!("something's wrong in <{n}>"));
            }
            let k = r.name()?;
            r.space();
            if !r.eat("=") {
                return Err(format!("{k} needs a value: {k}=\"..\""));
            }
            r.space();
            let q = if r.eat("\"") { "\"" } else if r.eat("'") { "'" } else { return Err(format!("the value of {k} has to be in quotes")) };
            let v = r.until(q)?;
            if v.contains('<') {
                return Err(format!("the value of {k} never ends, or has a < in it. that has to be &lt;"));
            }
            // a line break in a value counts as a space
            let v = decode(&v.replace("\r\n", " ").replace(['\n', '\t', '\r'], " "))?;
            match k.strip_prefix("xmlns:") {
                Some(p) => {
                    if !d.spaces.iter().any(|x| x.1 == v) {
                        d.spaces.push((p.into(), v.clone()));
                    }
                    known.push((p.into(), v));
                }
                None if k == "xmlns" => return Err("xmlns needs a short name, like xmlns:android".into()),
                None => raw.push((k, v)),
            }
        };
        let full = |n: &str| match n.split_once(':') {
            None => Ok((String::new(), n.to_string())),
            Some((p, n)) => known.iter().rfind(|k| k.0 == p).map(|k| (k.1.clone(), n.to_string())).ok_or(format!("nothing says what {p}: is, there's an xmlns:{p}=\"..\" missing")),
        };
        let (uri, name) = full(n)?;
        let mut attrs: Vec<(String, String, String)> = vec![];
        for (k, v) in raw {
            let (u, k) = full(k)?;
            if attrs.iter().any(|a| a.0 == u && a.1 == k) {
                return Err(format!("{k} is in there twice"));
            }
            attrs.push((u, k, v));
        }
        d.add(Node::Open(Tag { uri, name, attrs }), line);
        if closed {
            known.truncate(had);
            d.add(Node::Close, line);
            *done = open.is_empty();
        } else {
            open.push((n, had));
        }
    } else {
        let rest = r.rest();
        let n = rest.find('<').unwrap_or(rest.len());
        r.at += n;
        let t = decode(&rest[..n])?;
        if !open.is_empty() {
            d.add(Node::Text(t), line);
        } else if !t.trim().is_empty() {
            return Err("there's text outside of everything".into());
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_people_write() {
        let d = read("\u{feff}<?xml version='1.0'?>\r\n<!-- hi -->\n<a xmlns:x=\"u\" x:b = '1 &amp; &#x41;'>t<![CDATA[<&]]>u\n<x:c/></a>\n").unwrap();
        let tag = |uri: &str, name: &str, attrs| Node::Open(Tag { uri: uri.into(), name: name.into(), attrs });
        assert_eq!(d.nodes, [tag("", "a", vec![("u".into(), "b".into(), "1 & A".into())]), Node::Text("t<&u\n".into()), tag("u", "c", vec![]), Node::Close, Node::Close]);
        assert_eq!(d.lines, [3, 3, 4, 4, 4]);
        for (s, why) in [("", "nothing"), ("<a>", "never gets closed"), ("<a></b>", "not the same"), ("<a/><b/>", "second"), ("<a b=1/>", "quotes"), ("<a b='&x;'/>", "&x;"), ("<!DOCTYPE a><a/>", "<!"),
            ("<a x:b=''/>", "xmlns:x"), ("<a b='' b=''/>", "twice"), ("x<a/>", "outside"), ("<a>&</a>", "&amp;"), ("<a b='", "no '"), ("<a>\n<b\n", "line 2")] {
            let e = read(s).err().unwrap();
            assert!(e.contains(why), "{s}: {e}");
        }
    }
}
