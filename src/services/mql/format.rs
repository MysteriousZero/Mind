pub fn format_mql(source: &str) -> String {
    let mut out = String::with_capacity(source.len() + 32);
    let bytes = source.as_bytes();
    let mut i = 0usize;
    let mut indent = 0usize;
    let mut in_str: Option<u8> = None;

    let push_indent = |buf: &mut String, level: usize| {
        for _ in 0..level {
            buf.push_str("  ");
        }
    };

    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = in_str {
            let ch = source[i..].chars().next().unwrap_or(' ');
            out.push(ch);
            if b == b'\\' && i + 1 < bytes.len() {
                i += ch.len_utf8();
                if let Some(next_ch) = source[i..].chars().next() {
                    out.push(next_ch);
                    i += next_ch.len_utf8();
                }
                continue;
            }
            if b == q {
                in_str = None;
            }
            i += ch.len_utf8();
            continue;
        }

        if b == b'"' || b == b'\'' {
            in_str = Some(b);
            out.push(b as char);
            i += 1;
            continue;
        }

        if b == b'/' {
            if bytes.get(i + 1) == Some(&b'/') {
                while i < bytes.len() {
                    let ch = source[i..].chars().next().unwrap_or('\n');
                    out.push(ch);
                    i += ch.len_utf8();
                    if ch == '\n' {
                        push_indent(&mut out, indent);
                        break;
                    }
                }
                continue;
            }
            if bytes.get(i + 1) == Some(&b'*') {
                out.push_str("/*");
                i += 2;
                while i < bytes.len() {
                    if bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'/') {
                        out.push_str("*/");
                        i += 2;
                        break;
                    }
                    let ch = source[i..].chars().next().unwrap_or(' ');
                    out.push(ch);
                    i += ch.len_utf8();
                }
                continue;
            }
            // Regex literal `/pattern/flags`
            out.push('/');
            i += 1;
            while i < bytes.len() {
                let ch = source[i..].chars().next().unwrap_or('/');
                out.push(ch);
                i += ch.len_utf8();
                if ch == '\\' && i < bytes.len() {
                    if let Some(esc) = source[i..].chars().next() {
                        out.push(esc);
                        i += esc.len_utf8();
                    }
                    continue;
                }
                if ch == '/' {
                    while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
                        out.push(bytes[i] as char);
                        i += 1;
                    }
                    break;
                }
            }
            continue;
        }

        if b.is_ascii_whitespace() {
            if !out.ends_with([' ', '\n', '(', '[', '{']) {
                out.push(' ');
            }
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            continue;
        }

        match b {
            b'{' | b'[' => {
                if out.ends_with(' ') && out.chars().rev().nth(1) == Some(':') {
                    // keep single space after `:`
                }
                out.push(b as char);
                indent += 1;
                out.push('\n');
                push_indent(&mut out, indent);
            }
            b'}' | b']' => {
                while out.ends_with(' ') {
                    out.pop();
                }
                if !out.ends_with('\n') {
                    out.push('\n');
                }
                indent = indent.saturating_sub(1);
                push_indent(&mut out, indent);
                out.push(b as char);
            }
            b',' => {
                while out.ends_with(' ') {
                    out.pop();
                }
                out.push(',');
                out.push('\n');
                push_indent(&mut out, indent);
            }
            b':' => {
                while out.ends_with(' ') {
                    out.pop();
                }
                out.push_str(": ");
            }
            _ => {
                let ch = source[i..].chars().next().unwrap_or(' ');
                out.push(ch);
                i += ch.len_utf8();
                continue;
            }
        }
        i += 1;
    }

    out.trim().to_string()
}
