//! M0 grammar: [bars *] numerator / denominator [@ bpm] [[group + ...]]
//! A top-level '+' joins sections. Spaces never join two separate numbers.

#[derive(Debug, Clone)]
pub struct Score {
    sections: Vec<Section>,
    bars: u32,
}

#[derive(Debug, Clone)]
pub struct Section {
    pub bars: u32,
    pub numerator: u32,
    pub denominator: u32,
    pub bpm: u32,
    pub groups: Vec<u32>,
}

impl Score {
    pub fn parse(text: &str, default_bpm: u32) -> Result<Self, String> {
        if !(1..=600).contains(&default_bpm) {
            return Err("默认 BPM 应为 1–600 的整数".into());
        }
        let mut input = Input(text.trim_start());
        let mut sections = Vec::new();
        let mut bars = 0;
        loop {
            let index = sections.len() + 1;
            if index > 4096 {
                return Err("M0 最多支持 4096 段".into());
            }
            let section = input
                .section(default_bpm)
                .map_err(|e| format!("第 {index} 段：{e}"))?;
            bars += section.bars;
            if bars > 1_000_000 {
                return Err(format!("第 {index} 段：总长度超过 100 万小节"));
            }
            sections.push(section);
            if input.0.is_empty() {
                break;
            }
            if !input.eat('+') {
                let fragment: String = input.0.chars().take(16).collect();
                return Err(format!(
                    "第 {index} 段：需要 + 连接下一段，遇到「{fragment}」"
                ));
            }
        }
        Ok(Self { sections, bars })
    }

    pub fn sections(&self) -> &[Section] {
        &self.sections
    }
    pub fn bars(&self) -> u32 {
        self.bars
    }
    pub fn beats(&self) -> u32 {
        self.sections.iter().map(|s| s.bars * s.numerator).sum()
    }
}

struct Input<'a>(&'a str);

impl Input<'_> {
    fn eat(&mut self, mark: char) -> bool {
        if let Some(rest) = self.0.strip_prefix(mark) {
            self.0 = rest.trim_start();
            true
        } else {
            false
        }
    }

    fn number(&mut self, name: &str, max: u32) -> Result<u32, String> {
        let n = self.0.bytes().take_while(u8::is_ascii_digit).count();
        let (value, rest) = self.0.split_at(n);
        self.0 = rest.trim_start();
        value
            .parse::<u32>()
            .ok()
            .filter(|v| (1..=max).contains(v))
            .ok_or_else(|| format!("{name}应为 1–{max} 的整数"))
    }

    fn section(&mut self, default_bpm: u32) -> Result<Section, String> {
        let first = self.number("小节数或分子", 1_000_000)?;
        let (bars, numerator) = if self.eat('*') {
            (first, self.number("分子", 64)?)
        } else if first <= 64 {
            (1, first)
        } else {
            return Err("分子不能超过 64，指定小节数请使用 *".into());
        };
        if !self.eat('/') {
            return Err("拍号缺少 /，例如 7/8".into());
        }
        let denominator = self.number("分母", 64)?;
        let bpm = if self.eat('@') {
            self.number("BPM", 600)?
        } else {
            default_bpm
        };
        let mut groups = Vec::new();
        if self.eat('[') {
            let mut sum = 0;
            loop {
                let group = self.number("重音组长", 64)?;
                sum += group;
                if sum > numerator {
                    return Err(format!("分组总和超过分子 {numerator}"));
                }
                groups.push(group);
                if self.eat(']') {
                    break;
                }
                if !self.eat('+') {
                    return Err("分组缺少 + 或 ]".into());
                }
            }
            if sum != numerator {
                return Err(format!("分组总和为 {sum}，应等于分子 {numerator}"));
            }
        }
        Ok(Section {
            bars,
            numerator,
            denominator,
            bpm,
            groups,
        })
    }
}
