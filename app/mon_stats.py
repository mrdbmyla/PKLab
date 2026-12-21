HP_TYPES = ["Combat", "Vol", "Poison", "Sol", "Roche", "Insecte", "Spectre", "Acier",
            "Feu", "Eau", "Plante", "Electrik", "Psy", "Glace", "Dragon", "Tenebres"]
EV_KEYS = ("hp", "atk", "def", "spa", "spd", "spe")
IV_KEYS = ("hp", "atk", "def", "spe", "spa", "spd")


def _int(value, low, high):
    return value if type(value) is int and low <= value <= high else None


def hidden_power_gen2(atk, df, spe, spc):
    values = [_int(v, 0, 15) for v in (atk, df, spe, spc)]
    if None in values:
        return None
    atk, df, spe, spc = values
    bits = (atk >> 3) + 2 * (df >> 3) + 4 * (spe >> 3) + 8 * (spc >> 3)
    return {"type": HP_TYPES[4 * (atk % 4) + df % 4], "power": (5 * bits + spc % 4) // 2 + 31}


def hidden_power(ivs, fixed_power=False):
    if not isinstance(ivs, dict):
        return None
    if ivs.get("dv") is True:
        return hidden_power_gen2(ivs.get("atk"), ivs.get("def"), ivs.get("spe"), ivs.get("spa"))
    values = [_int(ivs.get(k), 0, 31) for k in IV_KEYS]
    if None in values:
        return None
    type_sum = sum((v & 1) << i for i, v in enumerate(values))
    power = 60 if fixed_power else sum(((v >> 1) & 1) << i for i, v in enumerate(values)) * 40 // 63 + 30
    return {"type": HP_TYPES[type_sum * 15 // 63], "power": power}


def clean_evs(evs):
    if not isinstance(evs, dict):
        return None
    values = {k: _int(evs.get(k), 0, 255) for k in EV_KEYS}
    return None if None in values.values() else values
