//! 零依赖实时算式与存储单位换算引擎
//!
//! 支持：
//! - 四则运算、括号、幂运算与百分比：`1024 * 64`、`(3.5 + 1.5) * 12`、`2^10`、`20% * 500`
//! - 存储单位直算：`256gb to mb`、`1.5 tb in gb`、`4096kb to mb`

#[derive(Debug, Clone, PartialEq)]
pub struct CalcResult {
    pub expression: String,
    pub formatted: String,
    pub raw_copy: String,
}

/// 尝试对用户输入求值；纯数字或非法表达式返回 None，避免误干扰普通文件搜索
pub fn evaluate_query(input: &str) -> Option<CalcResult> {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed.len() > 160 {
        return None;
    }

    // 优先检测存储单位换算（例如 `256gb to mb`、`1.5 TB in GB`）
    if let Some(conv) = try_storage_conversion(trimmed) {
        return Some(conv);
    }

    // 必须至少包含一个运算符，防止输入纯年份或编号（如 `2025`）时误弹出计算器
    if !trimmed
        .chars()
        .any(|c| matches!(c, '+' | '-' | '*' | '/' | '^' | '%'))
    {
        return None;
    }

    let tokens = tokenize(trimmed)?;
    let mut parser = Parser { tokens, pos: 0 };
    let val = parser.parse_expr()?;
    if parser.pos != parser.tokens.len() || !val.is_finite() {
        return None;
    }

    let formatted = format_number(val);
    Some(CalcResult {
        expression: trimmed.to_string(),
        raw_copy: formatted.clone(),
        formatted,
    })
}

fn try_storage_conversion(input: &str) -> Option<CalcResult> {
    let lower = input.to_lowercase();
    let (lhs, rhs) = lower
        .split_once(" to ")
        .or_else(|| lower.split_once(" in "))
        .or_else(|| lower.split_once("->"))?;

    let (num, src_unit) = split_number_and_unit(lhs.trim())?;
    let dst_unit = rhs.trim();

    let src_factor = storage_unit_bytes(src_unit)?;
    let dst_factor = storage_unit_bytes(dst_unit)?;
    let bytes = num * src_factor;
    let converted = bytes / dst_factor;
    if !converted.is_finite() {
        return None;
    }

    let num_str = format_number(converted);
    let unit_upper = canonical_unit(dst_unit);
    Some(CalcResult {
        expression: input.trim().to_string(),
        formatted: format!("{num_str} {unit_upper}"),
        raw_copy: num_str,
    })
}

fn split_number_and_unit(s: &str) -> Option<(f64, &str)> {
    let idx = s.find(|c: char| !c.is_ascii_digit() && c != '.' && c != ' ')?;
    let num: f64 = s[..idx].trim().parse().ok()?;
    let unit = s[idx..].trim();
    if unit.is_empty() {
        return None;
    }
    Some((num, unit))
}

fn storage_unit_bytes(unit: &str) -> Option<f64> {
    match unit.trim() {
        "b" | "byte" | "bytes" => Some(1.0),
        "k" | "kb" | "kib" => Some(1024.0),
        "m" | "mb" | "mib" => Some(1024.0 * 1024.0),
        "g" | "gb" | "gib" => Some(1024.0 * 1024.0 * 1024.0),
        "t" | "tb" | "tib" => Some(1024.0 * 1024.0 * 1024.0 * 1024.0),
        "p" | "pb" | "pib" => Some(1024.0 * 1024.0 * 1024.0 * 1024.0 * 1024.0),
        _ => None,
    }
}

fn canonical_unit(unit: &str) -> &'static str {
    match unit.trim() {
        "b" | "byte" | "bytes" => "B",
        "k" | "kb" | "kib" => "KB",
        "m" | "mb" | "mib" => "MB",
        "g" | "gb" | "gib" => "GB",
        "t" | "tb" | "tib" => "TB",
        "p" | "pb" | "pib" => "PB",
        _ => "",
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Num(f64),
    Plus,
    Minus,
    Star,
    Slash,
    Caret,
    Percent,
    LParen,
    RParen,
}

fn tokenize(input: &str) -> Option<Vec<Token>> {
    let mut tokens = Vec::new();
    let bytes = input.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        match bytes[i] {
            b' ' | b'\t' => i += 1,
            b'+' => {
                tokens.push(Token::Plus);
                i += 1;
            }
            b'-' => {
                tokens.push(Token::Minus);
                i += 1;
            }
            b'*' => {
                tokens.push(Token::Star);
                i += 1;
            }
            b'/' => {
                tokens.push(Token::Slash);
                i += 1;
            }
            b'^' => {
                tokens.push(Token::Caret);
                i += 1;
            }
            b'%' => {
                tokens.push(Token::Percent);
                i += 1;
            }
            b'(' => {
                tokens.push(Token::LParen);
                i += 1;
            }
            b')' => {
                tokens.push(Token::RParen);
                i += 1;
            }
            b'0'..=b'9' | b'.' => {
                let start = i;
                while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                    i += 1;
                }
                let num: f64 = input[start..i].parse().ok()?;
                tokens.push(Token::Num(num));
            }
            _ => return None,
        }
    }

    if tokens.is_empty() {
        None
    } else {
        Some(tokens)
    }
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn parse_expr(&mut self) -> Option<f64> {
        let mut left = self.parse_term()?;
        while let Some(tok) = self.peek() {
            match tok {
                Token::Plus => {
                    self.pos += 1;
                    left += self.parse_term()?;
                }
                Token::Minus => {
                    self.pos += 1;
                    left -= self.parse_term()?;
                }
                _ => break,
            }
        }
        Some(left)
    }

    fn parse_term(&mut self) -> Option<f64> {
        let mut left = self.parse_power()?;
        while let Some(tok) = self.peek() {
            match tok {
                Token::Star => {
                    self.pos += 1;
                    left *= self.parse_power()?;
                }
                Token::Slash => {
                    self.pos += 1;
                    let right = self.parse_power()?;
                    if right == 0.0 {
                        return None;
                    }
                    left /= right;
                }
                _ => break,
            }
        }
        Some(left)
    }

    fn parse_power(&mut self) -> Option<f64> {
        let base = self.parse_unary()?;
        if matches!(self.peek(), Some(Token::Caret)) {
            self.pos += 1;
            let exp = self.parse_power()?;
            Some(base.powf(exp))
        } else {
            Some(base)
        }
    }

    fn parse_unary(&mut self) -> Option<f64> {
        match self.peek() {
            Some(Token::Minus) => {
                self.pos += 1;
                Some(-self.parse_unary()?)
            }
            Some(Token::Plus) => {
                self.pos += 1;
                self.parse_unary()
            }
            _ => self.parse_postfix(),
        }
    }

    fn parse_postfix(&mut self) -> Option<f64> {
        let mut val = self.parse_primary()?;
        while matches!(self.peek(), Some(Token::Percent)) {
            self.pos += 1;
            val /= 100.0;
        }
        Some(val)
    }

    fn parse_primary(&mut self) -> Option<f64> {
        match self.peek()?.clone() {
            Token::Num(n) => {
                self.pos += 1;
                Some(n)
            }
            Token::LParen => {
                self.pos += 1;
                let inner = self.parse_expr()?;
                if !matches!(self.peek(), Some(Token::RParen)) {
                    return None;
                }
                self.pos += 1;
                Some(inner)
            }
            _ => None,
        }
    }
}

fn format_number(val: f64) -> String {
    if (val - val.round()).abs() < 1e-9 && val.abs() < 1e15 {
        format!("{}", val.round() as i64)
    } else {
        let s = format!("{val:.6}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_arithmetic_and_percentages() {
        assert_eq!(evaluate_query("(3.5 + 1.5) * 12").unwrap().formatted, "60");
        assert_eq!(evaluate_query("2^10").unwrap().formatted, "1024");
        assert_eq!(evaluate_query("20% * 500").unwrap().formatted, "100");
        assert_eq!(evaluate_query("2025"), None);
    }

    #[test]
    fn converts_storage_units() {
        let res = evaluate_query("2gb to mb").unwrap();
        assert_eq!(res.formatted, "2048 MB");
        assert_eq!(res.raw_copy, "2048");

        let res2 = evaluate_query("512 mb in gb").unwrap();
        assert_eq!(res2.formatted, "0.5 GB");
    }
}
