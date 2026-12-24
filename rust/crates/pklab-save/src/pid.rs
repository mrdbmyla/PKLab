use crate::error::{Error, Result};
use pklab_data::pyrand::PyRandom;

pub const ALL_SHINY: u32 = 0x10000;
const FORCED: &str = "Cette ROM force tous les Pokémon à être chromatiques";

fn unown_form(pid: u32) -> u32 {
    ((pid >> 24 & 3) << 6 | (pid >> 16 & 3) << 4 | (pid >> 8 & 3) << 2 | (pid & 3)) % 28
}

fn high_group(pid: u32) -> bool {
    (pid >> 16) % 10 < 5
}

pub struct PidRequest {
    pub pid: u32,
    pub tid: u16,
    pub sid: u16,
    pub nature: u32,
    pub species: Option<u32>,
    pub shiny: Option<bool>,
    pub threshold: u32,
}

pub fn new_pid(request: &PidRequest) -> Result<u32> {
    let &PidRequest {
        pid,
        nature,
        threshold,
        ..
    } = request;
    let ids = u32::from(request.tid ^ request.sid);
    let unown = request.species == Some(201);
    let was_shiny = ids ^ pid >> 16 ^ pid & 0xFFFF;
    let shiny = request.shiny.unwrap_or(was_shiny < threshold);
    if !shiny && threshold == ALL_SHINY {
        return Err(Error::value(FORCED));
    }
    if shiny {
        let mut lows: Vec<u32> = (pid & 0xFF..0x10000).step_by(256).collect();
        if unown {
            lows.extend((pid & 1..0x10000).step_by(2));
        }
        for low in lows {
            for shiny_xor in 0..threshold.min(8) {
                let high = ids ^ low ^ shiny_xor;
                let found = high << 16 | low;
                if found % 25 == nature
                    && (!unown || unown_form(found) == unown_form(pid))
                    && (request.species != Some(265) || high_group(found) == high_group(pid))
                {
                    return Ok(found);
                }
            }
        }
        return Err(Error::value("Aucun PID chromatique compatible trouvé"));
    }
    let mut rng = PyRandom::from_int(u64::from(pid ^ nature));
    for _ in 0..2_000_000 {
        let low = (rng.below(256) as u32) << 8 | pid & 0xFF;
        let high = rng.below(0x10000) as u32;
        let found = high << 16 | low;
        if found % 25 == nature
            && ids ^ high ^ low >= threshold
            && high_group(found) == high_group(pid)
            && (!unown || unown_form(found) == unown_form(pid))
        {
            return Ok(found);
        }
    }
    Err(Error::value("aucun PID trouvé pour cette nature"))
}

pub fn pid_with_shiny(tid: u16, sid: u16, pid: u32, shiny: bool, limit: u32) -> Result<u32> {
    let low = pid & 0xFFFF;
    let ids = u32::from(tid ^ sid);
    let current = ids ^ low ^ pid >> 16;
    if (current < limit) == shiny {
        return Ok(pid);
    }
    if !shiny && limit == ALL_SHINY {
        return Err(Error::value(FORCED));
    }
    let target = if shiny {
        current % limit.clamp(1, 8)
    } else if current ^ 0x8000 < limit {
        limit.max(0xFFFE | current & 1)
    } else {
        current ^ 0x8000
    };
    Ok((ids ^ low ^ target) << 16 | low)
}
