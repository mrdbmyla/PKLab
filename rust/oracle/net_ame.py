import i18n
import soul_link
from pokedata import SPECIES
from social_relay import SocialError


def refusal(value, kind):
    if isinstance(value, dict) and "refused" in value:
        raise kind(value["refused"])


class Script:
    def __init__(self):
        self.state, self.log = {}, []

    @property
    def me(self):
        return self.state["me"]

    @property
    def soul_party(self):
        return dict(enumerate(self.state.get("party") or []))

    @property
    def soul_rules(self):
        return None

    @soul_rules.setter
    def soul_rules(self, rules):
        self.log.append({**rules, "call": "rules"})

    def _name(self, species):
        return (SPECIES.get(species) or (None,))[0]

    def soul_status(self, rom, session, *, active, lost=(), kept=(), buried=(), starter=None, team=None):
        self.log.append({"session": session, "active": active, "lost": list(lost), "kept": list(kept), "buried": list(buried),
                         "starter": starter, "team": team, "call": "status"})
        if starter is not None or team is not None:
            refusal(self.state.get("choice"), ValueError)
        return self.state.get("report") or {}

    def soul_edit(self, rom, session, area, kind, identity=None, label=None):
        self.log.append({"session": session, "area": area, "kind": kind, "identity": identity, "label": label, "call": "edit"})
        refusal(self.state.get("edit"), ValueError)
        return self.state.get("edit")

    def coop_request(self, action, session, encounters=None, fix=None):
        self.log.append({"action": action.removeprefix("coop_soul_"), "session": session, "encounters": encounters, "fix": fix, "call": "request"})
        refusal(self.state.get("answer"), SocialError)
        return {"soul": self.state["answer"]}


class Soul:
    def __init__(self, client, session, lang):
        i18n.set_lang(lang)
        self.script = Script()
        self.link = soul_link.SoulLink(client or self.script, self.script, session, "rom", faint=self.faint)

    def faint(self, identities):
        self.script.log.append({"list": sorted(identities), "call": "faint"})

    def call(self, op, script=None, rush=False, **call):
        if script is not None:
            self.script.state = script
        if rush:
            self.link.next_sync = 0.0
        try:
            out = {"ok": getattr(self.link, op)(**call)}
        except SocialError as error:
            out = {"refused": str(error)}
        except Exception:
            out = {"error": True}
        out["log"], self.script.log = self.script.log, []
        out["notices"] = list(self.link.notices)
        self.link.notices.clear()
        return out
