//! 数値の代わりに書く式。割り切れない寸法を `"1820/3"` のように、桁を切らずに書けるようにする。
//!
//! 使えるのは、数、`+`、`-`、`*`、`/`、かっこだけ。単位や名前は書けない。

/// かっこと符号を重ねられる深さ。書き誤りの長い式で、呼び出しが深くなりすぎるのを防ぐ
const MAX_DEPTH: usize = 32;

/// 式の値。式として読めないか、値が有限でなければ None
pub(crate) fn evaluate(text: &str) -> Option<f64> {
    let mut f = Formula { rest: text.trim_start(), depth: 0 };
    let v = f.sum()?;
    (f.rest.is_empty() && v.is_finite()).then_some(v)
}

struct Formula<'a> {
    /// まだ読んでいない部分。先頭に空白はない
    rest: &'a str,
    depth: usize,
}

impl Formula<'_> {
    fn take(&mut self, c: char) -> bool {
        let next = self.rest.strip_prefix(c);
        self.rest = next.map_or(self.rest, str::trim_start);
        next.is_some()
    }
    fn sum(&mut self) -> Option<f64> {
        let mut v = self.product()?;
        loop {
            if self.take('+') {
                v += self.product()?;
            } else if self.take('-') {
                v -= self.product()?;
            } else {
                return Some(v);
            }
        }
    }
    fn product(&mut self) -> Option<f64> {
        let mut v = self.factor()?;
        loop {
            if self.take('*') {
                v *= self.factor()?;
            } else if self.take('/') {
                v /= self.factor()?;
            } else {
                return Some(v);
            }
        }
    }
    fn factor(&mut self) -> Option<f64> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return None;
        }
        let v = if self.take('-') {
            -self.factor()?
        } else if self.take('+') {
            self.factor()?
        } else if self.take('(') {
            let v = self.sum()?;
            self.take(')').then_some(v)?
        } else {
            self.number()?
        };
        self.depth -= 1;
        Some(v)
    }
    fn number(&mut self) -> Option<f64> {
        let end = self.rest.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(self.rest.len());
        let (digits, rest) = self.rest.split_at(end);
        // TOML の数と同じに、小数点の前後には数字を書く
        let is_whole = !digits.starts_with('.') && !digits.ends_with('.');
        self.rest = rest.trim_start();
        digits.parse().ok().filter(|_| is_whole)
    }
}

#[cfg(test)]
mod tests {
    use super::evaluate;

    #[test]
    fn follows_the_usual_order() {
        for (text, value) in [
            ("1/3", 1.0 / 3.0),
            ("1820 / 3", 1820.0 / 3.0),
            ("910*2 - 105/2", 1767.5),
            ("10-4-3", 3.0),
            ("100/5/2", 10.0),
            ("-(910 + 455) * 0.4", -546.0),
            ("2*-3", -6.0),
            (" +7.5 ", 7.5),
            ("((1+2)*(3+4))", 21.0),
        ] {
            assert_eq!(evaluate(text), Some(value), "{text}");
        }
    }

    #[test]
    fn refuses_what_is_not_a_formula() {
        let deep = format!("{}1{}", "(".repeat(100_000), ")".repeat(100_000));
        let signs = format!("{}1", "-".repeat(100_000));
        for text in [
            "", " ", "1/", "/3", "1 2", "(1", "1)", "()", "1/0", "0/0", "1.2.3", ".5", "5.", "1e3", "1,000",
            "910mm", "inf", "NaN", "X1", "1//2", "2**3", &deep, &signs,
        ] {
            assert_eq!(evaluate(text), None, "{}", text.get(..20).unwrap_or(text));
        }
    }

    #[test]
    fn long_sums_do_not_go_deeper() {
        assert_eq!(evaluate(&vec!["(1)"; 1000].join("+")), Some(1000.0));
    }
}
