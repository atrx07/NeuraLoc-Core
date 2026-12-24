use serde::Serialize;

// stable-diffusion.cpp 9c4cbc6, src/core/console_output.cpp. Redirected stdout
// uses a 50-column bar. A carriage return starts a frame and ESC[K completes
// it immediately, even when there is no newline until the last sampling step.
const PREFIX: &[u8] = b"\r  |";
const END: &[u8] = b"\x1b[K";
const BAR_WIDTH: usize = 50;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Sampling {
    pub completed: u32,
    pub total: u32,
    pub eta_seconds: Option<u32>,
}

pub(super) struct Decoder {
    expected: u32,
    frame: [u8; 128],
    len: usize,
}

impl Decoder {
    pub fn new(expected: u32) -> Self {
        Self {
            expected,
            frame: [0; 128],
            len: 0,
        }
    }

    pub fn push(&mut self, chunk: &[u8], mut report: impl FnMut(Sampling)) {
        for &byte in chunk {
            if byte == b'\r' {
                self.len = 0;
            }
            if self.len == self.frame.len()
                || byte == b'\n'
                || (self.len < PREFIX.len() && byte != PREFIX[self.len])
            {
                self.len = 0;
                continue;
            }
            self.frame[self.len] = byte;
            self.len += 1;
            if self.frame[..self.len].ends_with(END) {
                let data = &self.frame[PREFIX.len()..self.len - END.len()];
                if let Some(step) = parse_frame(data, self.expected) {
                    report(step);
                }
                self.len = 0;
            }
        }
    }
}

fn parse_frame(data: &[u8], expected: u32) -> Option<Sampling> {
    let (bar, text) = data.split_at_checked(BAR_WIDTH)?;
    let text = std::str::from_utf8(text).ok()?.strip_prefix("| ")?;
    let (count, timing) = text.split_once(" - ")?;
    let (step, total) = count.trim_start_matches(' ').split_once('/')?;
    let completed = number(step)?;
    let total = number(total)?;
    if total != expected || !(1..=total).contains(&completed) {
        return None;
    }

    // Weight loading has a different bar and speed unit. Ignore other counters,
    // including diagnostic text that merely mentions a fraction.
    let filled = completed as usize * BAR_WIDTH / total as usize;
    let (done, remaining) = bar.split_at(filled);
    if !done.iter().all(|&b| b == b'=')
        || (!remaining.is_empty()
            && (remaining[0] != b'>' || !remaining[1..].iter().all(|&b| b == b' ')))
    {
        return None;
    }

    let (speed, eta_seconds) = match timing.split_once(" - ETA ") {
        Some((speed, eta)) if completed < total => (speed, Some(parse_eta(eta)?)),
        Some(_) => return None,
        None => (timing, None),
    };
    let speed = speed.trim_start_matches(' ');
    let value = speed
        .strip_suffix("s/it")
        .or_else(|| speed.strip_suffix("it/s"))?;
    let (whole, fraction) = value.split_once('.')?;
    number(whole)?;
    number(fraction)?;
    if fraction.len() != 2 {
        return None;
    }
    Some(Sampling {
        completed,
        total,
        eta_seconds,
    })
}

fn number(value: &str) -> Option<u32> {
    if !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    value.parse().ok()
}

fn parse_eta(value: &str) -> Option<u32> {
    let (time, seconds) = value.rsplit_once(':')?;
    let (hours, minutes) = match time.split_once(':') {
        Some((hours, minutes)) => (number(hours)?, minutes),
        None => (0, time),
    };
    if minutes.len() != 2 || seconds.len() != 2 {
        return None;
    }
    let (minutes, seconds) = (number(minutes)?, number(seconds)?);
    if minutes >= 60 || seconds >= 60 {
        return None;
    }
    hours.checked_mul(3600)?.checked_add(minutes * 60 + seconds)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIRST: &[u8] = b"\r  |======>                                           | 1/8 -   2.05s/it - ETA 00:14\x1b[K";
    const LAST: &[u8] =
        b"\r  |==================================================| 8/8 -   1.09it/s\x1b[K\r\n";

    #[test]
    fn reads_each_split_and_consecutive_updates_without_waiting_for_newline() {
        for split in 0..=FIRST.len() {
            let mut decoder = Decoder::new(8);
            let mut seen = vec![];
            decoder.push(&FIRST[..split], |s| seen.push(s));
            decoder.push(&[&FIRST[split..], LAST].concat(), |s| seen.push(s));
            assert_eq!(
                seen,
                [
                    Sampling {
                        completed: 1,
                        total: 8,
                        eta_seconds: Some(14)
                    },
                    Sampling {
                        completed: 8,
                        total: 8,
                        eta_seconds: None
                    },
                ]
            );
        }
    }

    #[test]
    fn rejects_noise_weights_truncation_and_wrong_counts_then_resynchronizes() {
        let mut decoder = Decoder::new(8);
        let mut seen = vec![];
        for bytes in [
            &b"prompt 3/8 -   2.05s/it\x1b[K"[..],
            b"\r  |#######                                           | 1/8 - 123.44MB/s\x1b[K",
            b"\r  |======>                                           | 0/8 -   2.05s/it\x1b[K",
            b"\r  |==================================================| 9/8 -   2.05s/it\x1b[K",
            b"\r  |==================================================| 7/7 -   2.05s/it\x1b[K",
            b"\r  |======>                                           | 1/8 -   2.05s/it - ETA 00:60\x1b[K",
            b"\r  |======>                                           | 1/8 -   2.05s/it",
            b"\r  |",
            &vec![0xff; 128 * 1024],
            &FIRST[..FIRST.len() - 1],
            LAST,
        ] {
            decoder.push(bytes, |s| seen.push(s));
        }
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].completed, 8);
    }

    #[test]
    fn accepts_padded_counts_and_checks_eta_bounds() {
        let mut decoder = Decoder::new(50);
        let mut seen = vec![];
        decoder.push(b"\r  |=>                                                |  1/50 -  89.25s/it - ETA 1:12:53\x1b[K", |s| seen.push(s));
        assert_eq!(seen[0].eta_seconds, Some(4373));
        for bad in [
            "1:60:00",
            "1:00:99",
            "4294967295:00:00",
            "1:2",
            "-1:02",
            "12:34:56:78",
        ] {
            assert_eq!(parse_eta(bad), None);
        }
    }
}
