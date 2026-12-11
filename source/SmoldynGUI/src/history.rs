//! Molecule counts over time, for plotting.
//!
//! The simulation thread records the count of each species every `stride`
//! time steps. To keep memory and drawing time bounded on long runs, a full
//! history drops every other sample and doubles the stride, so samples stay
//! evenly spaced and cover the whole run.

/// Most samples kept. When full, every other sample is dropped.
pub const MAX_SAMPLES: usize = 4096;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct History {
    /// Counts the loads, so the window can tell one run's history from the next.
    pub load: u64,
    /// Species names; series `i` is species index `i + 1`.
    pub species: Vec<String>,
    /// Simulation time of each sample.
    pub times: Vec<f64>,
    /// Molecule counts: `counts[species][sample]`.
    pub counts: Vec<Vec<f64>>,
    /// Time steps between samples.
    stride: u64,
}

impl History {
    /// An empty history for load number `load`.
    pub fn new(load: u64, species: Vec<String>) -> History {
        let counts = vec![Vec::new(); species.len()];
        History { load, species, times: Vec::new(), counts, stride: 1 }
    }

    pub fn len(&self) -> usize { self.times.len() }

    pub fn is_empty(&self) -> bool { self.times.is_empty() }

    /// Time steps between samples.
    pub fn stride(&self) -> u64 { self.stride }

    /// Whether to record a sample after time step number `step`.
    pub fn wants(&self, step: u64) -> bool { step.is_multiple_of(self.stride) }

    /// Adds a sample. `counts[i]` is the count of species index `i + 1`; a
    /// species that appears during the run, such as from on-the-fly rule
    /// expansion, had no molecules before, so earlier samples are 0.
    /// `names` gives the species names when there are new ones.
    pub fn push(&mut self, time: f64, counts: &[i64], names: impl FnOnce() -> Vec<String>) {
        if self.times.last() == Some(&time) {
            return; // the last step was already recorded
        }
        if counts.len() > self.counts.len() {
            self.counts.resize(counts.len(), vec![0.0; self.times.len()]);
            self.species = names();
            self.species.resize(counts.len(), String::new());
        }
        self.times.push(time);
        for (series, &n) in self.counts.iter_mut().zip(counts.iter().chain(std::iter::repeat(&0))) {
            series.push(n as f64);
        }
        if self.times.len() >= MAX_SAMPLES {
            self.thin();
        }
    }

    /// The history as comma-separated values: a header row of "time" and
    /// the species names, then one row per sample.
    pub fn to_csv(&self) -> String {
        let quote = |s: &str| if s.contains([',', '"', '\n']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_string() };
        let mut out = String::from("time");
        for name in &self.species {
            out.push(',');
            out.push_str(&quote(name));
        }
        out.push('\n');
        for (k, t) in self.times.iter().enumerate() {
            out.push_str(&t.to_string());
            for series in &self.counts {
                out.push(',');
                out.push_str(&series[k].to_string());
            }
            out.push('\n');
        }
        out
    }

    /// Keeps every other sample, from the first, and doubles the stride.
    fn thin(&mut self) {
        fn keep_even(v: &mut Vec<f64>) {
            let mut i = 0;
            v.retain(|_| {
                i += 1;
                i % 2 == 1
            });
        }
        keep_even(&mut self.times);
        for series in &mut self.counts {
            keep_even(series);
        }
        self.stride *= 2;
    }
}

#[cfg(test)]
mod tests {
    use super::{History, MAX_SAMPLES};

    fn names() -> Vec<String> { vec!["A".into(), "B".into(), "C".into()] }

    #[test]
    fn long_runs_are_thinned_evenly() {
        let mut h = History::new(1, vec!["A".into()]);
        let mut step = 0u64;
        while step <= 100_000 {
            if h.wants(step) {
                h.push(step as f64, &[step as i64], names);
            }
            step += 1;
        }
        assert!(h.len() < MAX_SAMPLES && h.len() > MAX_SAMPLES / 2, "{}", h.len());
        assert_eq!(h.times[0], 0.0);
        let gap = h.times[1] - h.times[0];
        assert_eq!(gap, h.stride() as f64);
        assert!(h.times.windows(2).all(|w| w[1] - w[0] == gap), "evenly spaced");
        assert!(*h.times.last().unwrap() > 100_000.0 - gap, "covers the run");
        assert_eq!(h.counts[0], h.times, "counts stay with their times");
    }

    #[test]
    fn csv_has_a_header_and_a_row_per_sample() {
        let mut h = History::new(1, vec!["A".into(), "B,2".into()]);
        h.push(0.0, &[5, 0], names);
        h.push(0.5, &[3, 2], names);
        assert_eq!(h.to_csv(), "time,A,\"B,2\"\n0,5,0\n0.5,3,2\n");
    }

    #[test]
    fn new_species_start_at_zero_and_repeats_are_skipped() {
        let mut h = History::new(1, vec!["A".into()]);
        h.push(0.0, &[5], names);
        h.push(0.0, &[6], names);
        h.push(1.0, &[4, 0, 1], names);
        assert_eq!(h.species, names());
        assert_eq!(h.counts, vec![vec![5.0, 4.0], vec![0.0, 0.0], vec![0.0, 1.0]]);
    }
}
