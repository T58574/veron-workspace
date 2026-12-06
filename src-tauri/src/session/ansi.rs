/// Strips ANSI terminal escape sequences and normalizes newlines from raw byte stream
pub fn strip_ansi_escapes(input: &[u8]) -> String {
    let mut out: Vec<u8> = Vec::with_capacity(input.len());
    let mut i = 0;
    while i < input.len() {
        if input[i] == 0x1B {
            i += 1;
            if i < input.len() && input[i] == b'[' {
                // CSI sequence: ESC [ ... final_byte (0x40..=0x7E)
                i += 1;
                while i < input.len() && !(0x40..=0x7E).contains(&input[i]) {
                    i += 1;
                }
                if i < input.len() {
                    i += 1;
                }
            } else if i < input.len() && input[i] == b']' {
                // OSC sequence: ESC ] ... BEL (0x07) or ESC \ (0x1B 0x5C)
                i += 1;
                while i < input.len() {
                    if input[i] == 0x07 {
                        i += 1;
                        break;
                    }
                    if input[i] == 0x1B && i + 1 < input.len() && input[i + 1] == b'\\' {
                        i += 2;
                        break;
                    }
                    i += 1;
                }
            } else if i < input.len() && (input[i] == b'(' || input[i] == b')') {
                // Character set designation: ESC ( B, ESC ) 0, etc.
                i += 2;
            } else if i < input.len() {
                // 2-byte escape sequence: ESC <char>
                i += 1;
            }
        } else if input[i] == b'\r' {
            if i + 1 < input.len() && input[i + 1] == b'\n' {
                out.push(b'\n');
                i += 2;
            } else {
                // Standalone carriage return (e.g. progress bar): emit newline
                out.push(b'\n');
                i += 1;
            }
        } else {
            out.push(input[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).to_string()
}
