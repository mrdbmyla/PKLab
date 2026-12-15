from bw2_coop_actor import BW2Partner, PARTNER_ID, REQUEST
from bw2_coop_nameplate import PartnerNameplate, project_partner
from coop_direct import AutomaticMovement, PartnerPosition


class CoopPartyMovement:
    def __init__(self, client, state):
        self.client = client
        self.host_id = state["host"]
        self.host = client.me == self.host_id
        self.links = {}
        self.members = {}
        try:
            self.configure(state)
        except Exception:
            self.close()
            raise

    def configure(self, state):
        choices = {entry["peer"]: entry for entry in state["links"]}
        self.members = state["members"]
        for peer, (link_id, movement) in tuple(self.links.items()):
            if peer not in choices or choices[peer]["id"] != link_id:
                movement.close()
                del self.links[peer]
        for peer, entry in choices.items():
            if peer not in self.links:
                link_id = entry["id"]
                relay, stream = self.client.coop_transport(link_id, websocket=True)
                self.links[peer] = (link_id, AutomaticMovement(link_id, entry["offer"], relay, stream=stream))

    def connected(self):
        if self.host:
            return any(link.connected() for _, link in self.links.values())
        host = self.links.get(self.host_id)
        return bool(host and host[1].connected())

    def exchange(self, sequence, pose):
        peers = {}
        for peer, (_, link) in self.links.items():
            try:
                peers[peer] = link.exchange(sequence, pose)
            except OSError:
                peers[peer] = link.last_pose(pose)
        return peers if self.host or self.connected() else {}

    def last_pose(self, local):
        if not self.host and not self.connected():
            return {}
        return {peer: link.last_pose(local) for peer, (_, link) in self.links.items()}

    def route(self):
        routes = {route for _, link in self.links.values() if (route := link.route())}
        return "/".join(sorted(routes)) or None

    def wait_for_host(self):
        host = self.links.get(self.host_id)
        return bool(host and host[1].wait_for_host())

    def close(self):
        for _, link in self.links.values():
            link.close()
        self.links.clear()


class PartyAvatar:
    def __init__(self, reader, rom, seat):
        self.actor = BW2Partner(reader, rom, partner_id=PARTNER_ID - seat)
        self.track = PartnerPosition()
        self.last = None
        self.refresh = 0.0
        self.name = None
        self.label = None

    def hide(self):
        if self.label is not None:
            self.label.hide()

    def close_label(self):
        if self.label is not None:
            label, self.label = self.label, None
            try:
                label.close()
            except label.win.error:
                pass


class BW2PartyDisplay:
    def __init__(self, reader, rom, emulator):
        self.reader = reader
        self.rom = rom
        self.emulator = emulator
        self.avatars = {}
        self.order = 0

    def receive(self, members, poses, now, speed):
        actors = {}
        for peer, pose in poses.items():
            data = members[peer]
            seat = data["seat"]
            if pose is None and seat not in self.avatars:
                continue
            if seat not in self.avatars:
                self.avatars[seat] = PartyAvatar(self.reader, self.rom, seat)
            actors[seat] = pose, data.get("nickname")
        for seat, avatar in self.avatars.items():
            pose, avatar.name = actors.get(seat, (None, None))
            avatar.track.receive(pose, now, speed)

    def render(self, now, owner, canvas, embedded):
        avatars = tuple(self.avatars.values())
        if not avatars:
            return
        start = self.order % len(avatars)
        self.order += 1
        for avatar in avatars[start:] + avatars[:start]:
            pose = avatar.track.at(now)
            actor = avatar.actor
            if pose is None and actor.actor is None:
                avatar.close_label()
                continue
            if pose is None or now >= avatar.refresh or pose != avatar.last:
                waiting = actor.installed_hook is not None or actor._resident_hook() is not None
                if not waiting or actor._word(REQUEST) not in (1, 4):
                    if actor.update(pose):
                        avatar.last, avatar.refresh = pose, now + 0.25
            if not (pose and actor.actor and actor.scene and pose["zone"] == actor.scene[1] and avatar.name and embedded):
                avatar.hide()
                continue
            head = project_partner(actor._read, actor.scene[0], actor.actor)
            if avatar.label is None:
                avatar.label = PartnerNameplate(self.emulator)
            try:
                avatar.label.show(owner, canvas, head, avatar.name)
            except avatar.label.win.error:
                avatar.close_label()

    def remove(self):
        for avatar in self.avatars.values():
            if avatar.actor.actor is not None:
                avatar.actor.update(None)

    def close(self):
        for avatar in self.avatars.values():
            avatar.close_label()
