//! Borrow element names and attribute values for the duration of a parse.
use forma_model::EngineError;
use std::collections::BTreeMap;

#[derive(Debug)]
pub(super) struct XmlNode<'a> {
    pub(super) tag: &'a str,
    attrs: BTreeMap<&'a str, &'a str>,
    pub(super) children: Vec<XmlNode<'a>>,
}

impl<'a> XmlNode<'a> {
    pub(super) fn attr(&self, name: &str) -> Option<&'a str> {
        self.attrs.get(name).copied()
    }
}

pub(super) fn parse_xml_nodes(input: &str) -> Result<Vec<XmlNode<'_>>, EngineError> {
    let mut stack: Vec<XmlNode<'_>> = Vec::new();
    let mut roots: Vec<XmlNode<'_>> = Vec::new();
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let Some(lt) = input[i..].find('<') else {
            break;
        };
        i += lt + 1;
        if input[i..].starts_with("!--") {
            let Some(end) = input[i + 3..].find("-->") else {
                return Err(EngineError::Field("unclosed XML comment".into()));
            };
            i += 3 + end + 3;
            continue;
        }
        if input[i..].starts_with('?') || input[i..].starts_with('!') {
            let Some(gt) = input[i..].find('>') else {
                return Err(EngineError::Field("unclosed XML declaration".into()));
            };
            i += gt + 1;
            continue;
        }
        if input[i..].starts_with('/') {
            let Some(gt) = input[i..].find('>') else {
                return Err(EngineError::Field("unclosed closing XML tag".into()));
            };
            let close_name = input[i + 1..i + gt].trim();
            let mut node = stack
                .pop()
                .ok_or_else(|| EngineError::Field(format!("unexpected </{close_name}>")))?;
            if node.tag != close_name {
                return Err(EngineError::Field(format!(
                    "mismatched closing tag </{close_name}> for <{}>",
                    node.tag
                )));
            }
            // Match the complete closing name before projecting the local tag.
            node.tag = local_name(node.tag);
            if let Some(parent) = stack.last_mut() {
                parent.children.push(node);
            } else {
                roots.push(node);
            }
            i += gt + 1;
            continue;
        }
        let (mut node, self_closing, next_i) = parse_open_tag(input, i)?;
        i = next_i;
        if self_closing {
            node.tag = local_name(node.tag);
            if let Some(parent) = stack.last_mut() {
                parent.children.push(node);
            } else {
                roots.push(node);
            }
        } else {
            stack.push(node);
        }
    }
    if !stack.is_empty() {
        return Err(EngineError::Field("unclosed SVG element".into()));
    }
    Ok(roots)
}

fn local_name(tag: &str) -> &str {
    tag.rsplit_once(':').map_or(tag, |(_, local)| local)
}

fn parse_open_tag(input: &str, mut i: usize) -> Result<(XmlNode<'_>, bool, usize), EngineError> {
    let bytes = input.as_bytes();
    let start = i;
    while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' && bytes[i] != b'/'
    {
        i += 1;
    }
    let tag = &input[start..i];
    let mut attrs = BTreeMap::new();
    let mut self_closing = false;
    loop {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            return Err(EngineError::Field("unterminated XML tag".into()));
        }
        if bytes[i] == b'/' {
            self_closing = true;
            i += 1;
            if i < bytes.len() && bytes[i] == b'>' {
                i += 1;
                break;
            }
            return Err(EngineError::Field("malformed self-closing XML tag".into()));
        }
        if bytes[i] == b'>' {
            i += 1;
            break;
        }
        let k_start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'='
            && bytes[i] != b'>'
        {
            i += 1;
        }
        let key = &input[k_start..i];
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let val = if i < bytes.len() && bytes[i] == b'=' {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < bytes.len() && (bytes[i] == b'"' || bytes[i] == b'\'') {
                let quote = bytes[i];
                i += 1;
                let v_start = i;
                while i < bytes.len() && bytes[i] != quote {
                    i += 1;
                }
                if i >= bytes.len() {
                    return Err(EngineError::Field("unterminated attribute value".into()));
                }
                let v = &input[v_start..i];
                i += 1;
                v
            } else {
                let v_start = i;
                while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' {
                    i += 1;
                }
                &input[v_start..i]
            }
        } else {
            ""
        };
        if key == "style" {
            for decl in val.split(';') {
                if let Some((sk, sv)) = decl.split_once(':') {
                    attrs.insert(sk.trim(), sv.trim());
                }
            }
        } else {
            attrs.insert(key, val);
        }
    }
    Ok((
        XmlNode {
            tag,
            attrs,
            children: Vec::new(),
        },
        self_closing,
        i,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qualified_names_match_before_local_names_are_exposed() {
        let source =
            r#"<s:svg><s:g style="stroke: red; fill: none"><s:path d="M0 0"/></s:g></s:svg>"#;
        let roots = parse_xml_nodes(source).unwrap();
        let group = &roots[0].children[0];
        assert_eq!(roots[0].tag, "svg");
        assert_eq!(group.tag, "g");
        assert_eq!(group.attr("fill"), Some("none"));
        assert_eq!(group.children[0].tag, "path");
        assert_eq!(
            group.attr("stroke").unwrap().as_ptr(),
            source[source.find("red").unwrap()..].as_ptr()
        );
        assert!(parse_xml_nodes("<s:svg></other:svg>").is_err());
    }
}
