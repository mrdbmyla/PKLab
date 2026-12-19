import struct
from functools import partial

from bw2_coop_actor import BW2Partner, PARTNER_ID, REQUEST
from bw2_coop_nameplate import CAP_COLORS, PartnerNameplate, battle_icon_frame, project_partner, trade_icon_frame, valid_cap
from coop_ds_walk import NameTag
from coop_direct import AutomaticMovement, PartnerPosition
from nds_mem import MEMORY_ACCESS_ERRORS


class CoopPartyMovement:
    def __init__(self, client, state):
        self.client = client
        self.host_id = state["host"]
        self.original_host = client.me == self.host_id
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

    @property
    def host(self):
        if self.original_host:
            return True
        host = self.links.get(self.host_id)
        return not (host and host[1].connected())

    def connected(self):
        return any(link.connected() for _, link in self.links.values())

    def exchange(self, sequence, pose, *, battle=False, watching=None):
        peers = {}
        for peer, (_, link) in self.links.items():
            try:
                peers[peer] = link.exchange(sequence, pose, battle=battle, watching=peer == watching)
            except OSError:
                peers[peer] = link.last_pose(pose)
        return peers if self.host or self.connected() else {}

    def raw_peers(self):
        if not self.host and not self.connected():
            return {}
        return {peer: link.peer for peer, (_, link) in self.links.items() if link.peer is not None and link.connected()}

    def live_battles(self):
        if not self.host and not self.connected():
            return ()
        return tuple({"peer": peer, "nickname": member["nickname"]}
                     for peer, (_, link) in self.links.items()
                     if (member := self.members.get(peer)) and member.get("joined")
                     and member.get("nickname") and link.is_battling())

    def live_players(self):
        if not self.host and not self.connected():
            return ()
        return tuple({"peer": peer, "nickname": member["nickname"], "battle": bool(link.is_battling())}
                     for peer, (_, link) in self.links.items()
                     if (member := self.members.get(peer)) and member.get("joined")
                     and member.get("nickname") and link.connected())

    def last_pose(self, local):
        if not self.host and not self.connected():
            return {}
        return {peer: link.last_pose(local) for peer, (_, link) in self.links.items()}

    def route(self):
        routes = {route for _, link in self.links.values() if (route := link.route())}
        return "/".join(sorted(routes)) or None

    def wait_for_host(self):
        host = self.links.get(self.host_id)
        if host:
            host[1].wait_for_host(timeout=3.0)
        return True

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
        self.name_color = None
        self.peer = None
        self.label = None
        self.tag = None

    def hide(self):
        if self.label is not None:
            self.label.hide()
        if self.tag is not None:
            self.tag.hide()

    def close_label(self):
        for name in ("label", "tag"):
            window = getattr(self, name)
            if window is not None:
                setattr(self, name, None)
                try:
                    window.close()
                except window.win.error:
                    pass


class BW2PartyDisplay:
    def __init__(self, reader, rom, emulator, on_talk=None, on_spectate=None):
        self.reader = reader
        self.rom = rom
        self.emulator = emulator
        self.on_talk = on_talk
        self.on_spectate = on_spectate
        self.avatars = {}
        self.heads = {}
        self.order = 0
        self.local_cap = None
        self.local_name = None
        self.local_name_color = None
        self.cleaner = None
        self.next_cleanup = 0.0
        self.mouse_down = False

    def receive(self, members, poses, now, speed, me=None):
        profile = members.get(me, {})
        self.local_name = profile.get("nickname")
        self.local_name_color = profile.get("nameColor")
        actors = {}
        for peer, pose in poses.items():
            data = members.get(peer)
            if peer == me or not data or not data.get("joined", True):
                continue
            seat = data["seat"]
            if pose is None and seat not in self.avatars:
                continue
            if seat not in self.avatars:
                self.avatars[seat] = PartyAvatar(self.reader, self.rom, seat)
            actors[seat] = pose, data.get("nickname"), peer, data.get("nameColor")
        for seat, avatar in self.avatars.items():
            pose, avatar.name, avatar.peer, avatar.name_color = actors.get(seat, (None, None, None, None))
            if pose and pose.get("battle") and avatar.track.target and "cap" in avatar.track.target:
                pose = {**pose, "cap": avatar.track.target["cap"]}
            avatar.track.receive(pose, now, speed)

    def render(self, now, owner, canvas, embedded, cap=0, *, labels=True, invitations=()):
        self.heads.clear()
        local = self._show_local_cap(owner, canvas, embedded and labels, cap)
        if local is None and self.on_talk and embedded and labels:
            local = self.reader.read_coop_pose()
        avatars = tuple(self.avatars.values())
        if now >= self.next_cleanup:
            self.next_cleanup = now + 0.3
            if self.cleaner is None:
                self.cleaner = BW2Partner(self.reader, self.rom)
            keep = {avatar.actor.partner_id for avatar in avatars if avatar.track.target is not None}
            self.cleaner.remove_untracked(keep)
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
            fighting = pose.get("battle", False)
            head = project_partner(actor._read, actor.scene[0], actor.actor, battle=fighting)
            if head is not None:
                self.heads[avatar.peer] = head
            invited = avatar.peer in invitations and not fighting
            if not labels and not invited:
                avatar.hide()
                continue
            if avatar.label is None:
                avatar.label = PartnerNameplate(self.emulator)
            try:
                near = (local and local["zone"] == pose["zone"]
                        and abs(local["height"] - pose["height"]) <= 32768
                        and abs(local["x"] - pose["x"]) + abs(local["z"] - pose["z"]) <= 131072)
                talk = partial(self.on_talk, avatar.peer) if self.on_talk and (near or invited) else None
                if fighting and self.on_spectate:
                    talk = partial(self.on_spectate, avatar.peer)
                frame = trade_icon_frame(now) if invited and not fighting else None
                if frame is None and not fighting:
                    avatar.label.hide()
                    if avatar.tag is None:
                        avatar.tag = NameTag(self.emulator)
                    cap = pose.get("cap", 0)
                    color = CAP_COLORS[cap] if valid_cap(cap) and cap else avatar.name_color
                    avatar.tag.show_tag(owner, canvas, head, avatar.name, color, talk)
                else:
                    if avatar.tag is not None:
                        avatar.tag.hide()
                    avatar.label.show(owner, canvas, head, avatar.name, pose.get("cap", 0), pose["facing"], talk,
                                      invitation_frame=frame, battle_frame=battle_icon_frame(now) if fighting else None,
                                      plain_name=True, name_color=avatar.name_color)
            except avatar.label.win.error:
                avatar.close_label()
        if self.on_spectate:
            self._battle_click(canvas, avatars)

    def _battle_click(self, canvas, avatars):
        labels = [(avatar.peer, avatar.label) for avatar in avatars if avatar.label and avatar.label.battle_body]
        if not labels or not canvas:
            self.mouse_down = False
            return
        label = labels[0][1]
        down = bool(label.api.GetAsyncKeyState(label.constants.VK_LBUTTON) & 0x8000)
        clicked = down and not self.mouse_down
        self.mouse_down = down
        if not clicked:
            return
        win = label.win
        point = win.GetCursorPos()
        hwnd = win.WindowFromPoint(point)
        if hwnd != canvas and not win.IsChild(canvas, hwnd):
            return
        foreground = win.GetForegroundWindow()
        if not foreground or win.GetAncestor(foreground, 2) != win.GetAncestor(canvas, 2):
            return
        matches = []
        for peer, badge in labels:
            x, y, unit, bottom = badge.battle_body
            dx, dy = point[0] - x, point[1] - y
            if abs(dx) <= 11 * unit and -3 * unit <= dy <= 30 * unit and point[1] < bottom:
                matches.append((dx * dx + (dy - 12 * unit) ** 2, peer))
        if matches:
            self.on_spectate(min(matches)[1])

    def _show_local_cap(self, owner, canvas, embedded, cap):
        view = self.reader.read_coop_field() if (cap or self.local_name) and embedded and owner and canvas else None
        if view is None:
            if self.local_cap is not None:
                self.local_cap.hide()
            return
        field, actor, pose = view
        memory = self.reader
        def read(addr, size):
            if not memory.in_ram(addr) or not memory.in_ram(addr + size - 1):
                raise ValueError("Invalid DS address")
            return memory.pm.read_bytes(memory.host(addr), size)

        try:
            head = project_partner(read, field, actor)
        except (ValueError, struct.error, *MEMORY_ACCESS_ERRORS):
            head = None
        if self.local_cap is None:
            self.local_cap = PartnerNameplate(self.emulator)
        try:
            self.local_cap.show(owner, canvas, head, self.local_name, cap, pose["facing"],
                                plain_name=True, name_color=self.local_name_color)
        except self.local_cap.win.error:
            self.local_cap.close()
            self.local_cap = None
        return pose

    def remove(self):
        for avatar in self.avatars.values():
            if avatar.actor.actor is not None:
                avatar.actor.update(None)

    def close(self):
        if self.local_cap is not None:
            self.local_cap.close()
            self.local_cap = None
        for avatar in self.avatars.values():
            avatar.close_label()
