pub struct Budget {
    per_second: u32,
    second: Option<i64>,
    used: u32,
}

impl Default for Budget {
    fn default() -> Self {
        Self::new(8)
    }
}

impl Budget {
    pub fn new(per_second: u32) -> Self {
        Self {
            per_second,
            second: None,
            used: 0,
        }
    }

    pub fn allows(&mut self, now: f64) -> bool {
        let second = Some(now.floor() as i64);
        if self.second != second {
            self.second = second;
            self.used = 0;
        }
        let allowed = self.used < self.per_second;
        self.used += u32::from(allowed);
        allowed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_is_never_exceeded_at_any_speed() {
        let mut budget = Budget::default();
        let count = |budget: &mut Budget, from: f64| {
            let times = (0..1000).map(|i| from + f64::from(i) / 1000.0);
            times.filter(|now| budget.allows(*now)).count()
        };
        assert_eq!(count(&mut budget, 10.0), 8);
        assert_eq!(count(&mut budget, 11.0), 8);
    }
}
