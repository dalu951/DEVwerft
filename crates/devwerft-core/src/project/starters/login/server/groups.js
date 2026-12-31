// Gruppen teilen sich Einträge. Jedes Konto hat dazu eine Gruppe nur für sich. Hinein kommt nur,
// wer einen gültigen Einladungslink hat. Je Gruppe hat jedes Mitglied eine Rolle: `owner`
// verwaltet, `member` trägt ein, `reader` liest nur mit.
import { randomUUID } from "node:crypto";
import { inTransaction } from "./db.js";
import { Problem } from "./http.js";
import { HOUR, fingerprint, newCode } from "./links.js";

export const READ_ONLY = "In dieser Gruppe darfst du nur lesen.";
const INVITATION_SPAN = 7 * 24 * HOUR;
const INVITATION_USES = 20;
const OPERATOR_SPAN = 24 * HOUR;

/** Eine Einladung für genau ein Konto, das die App betreibt. Nur für `server/invite.js`. */
export function inviteOperator(db) {
  const code = newCode();
  db.prepare("INSERT INTO invitations (token_hash, group_id, uses_left, expires_at) VALUES (?, NULL, 1, ?)").run(fingerprint(code), Date.now() + OPERATOR_SPAN);
  return code;
}

export function createGroups(db) {
  const mine = db.prepare(`SELECT groups.id, groups.name, groups.personal, members.role FROM groups
    JOIN members ON members.group_id = groups.id WHERE members.user_id = ? ORDER BY groups.personal DESC, groups.name, groups.id`);
  const people = db.prepare(`SELECT users.id, users.email, members.role FROM members
    JOIN users ON users.id = members.user_id WHERE members.group_id = ? ORDER BY members.joined_at, users.email`);
  const membership = db.prepare(`SELECT members.role, groups.personal FROM members
    JOIN groups ON groups.id = members.group_id WHERE members.group_id = ? AND members.user_id = ?`);
  const insertGroup = db.prepare("INSERT INTO groups VALUES (?, ?, ?, ?)");
  const insertMember = db.prepare("INSERT INTO members VALUES (?, ?, ?, ?) ON CONFLICT DO NOTHING");
  const removeMember = db.prepare("DELETE FROM members WHERE group_id = ? AND user_id = ?");
  const removeGroup = db.prepare("DELETE FROM groups WHERE id = ?");
  const removeInvitation = db.prepare("DELETE FROM invitations WHERE group_id = ?");
  const changeRole = db.prepare("UPDATE members SET role = ? WHERE group_id = ? AND user_id = ?");
  // Gesperrte zählen nicht, sonst könnte niemand mehr die Gruppe verwalten.
  const active = "SELECT user_id FROM members JOIN users ON users.id = user_id WHERE group_id = :group AND blocked = 0";
  const managed = db.prepare(`${active} AND role = 'owner'`);
  const promote = db.prepare(`UPDATE members SET role = 'owner' WHERE group_id = :group
    AND NOT EXISTS (${active} AND role = 'owner')
    AND user_id = (${active} ORDER BY role = 'reader', joined_at, user_id LIMIT 1)`);
  const invitation = db.prepare(`SELECT invitations.token_hash, invitations.group_id, invitations.role, groups.name FROM invitations
    LEFT JOIN groups ON groups.id = invitations.group_id
    WHERE invitations.token_hash = ? AND invitations.uses_left > 0 AND invitations.expires_at > ?`);
  const now = () => new Date().toISOString();

  function create(user, name, personal) {
    const id = randomUUID();
    insertGroup.run(id, name, Number(personal), now());
    insertMember.run(id, user.id, "owner", now());
    return id;
  }

  /** Fremde Gruppen sind „nicht gefunden“, auch ob es sie gibt, bleibt offen. */
  function owned(user, id) {
    const found = membership.get(id, user.id);
    if (!found) throw new Problem(404, "Diese Gruppe gibt es nicht.");
    if (found.personal) throw new Problem(400, "Dieser Bereich gehört nur dir. Leg zum Teilen eine Gruppe an.");
    if (found.role !== "owner") throw new Problem(403, "Das darf nur, wer die Gruppe verwaltet.");
  }

  /**
   * Geht der Letzte, verschwindet die Gruppe. Verwaltet sie sonst niemand mehr, übernimmt, wer am
   * längsten dabei ist, möglichst jemand, der schon eintragen darf.
   */
  function depart(groupId, userId) {
    removeMember.run(groupId, userId);
    if (!people.all(groupId).length) removeGroup.run(groupId);
    else promote.run({ group: groupId });
  }

  function look(code) {
    const found = typeof code === "string" ? invitation.get(fingerprint(code), Date.now()) : undefined;
    if (!found) throw new Problem(410, "Dieser Einladungslink gilt nicht mehr. Lass dir einen neuen geben.");
    return found;
  }

  const groups = {
    /** Zu welcher Gruppe ein Link einlädt. Wirft, wenn er nicht gilt. */
    look,

    /** Nur innerhalb einer Transaktion: der eigene Bereich eines neuen Kontos. */
    welcome: (user) => create(user, "Nur für mich", true),

    /** Nur innerhalb einer Transaktion: löst die Einladung ein. */
    accept(user, code) {
      const found = look(code);
      const joins = found.group_id && insertMember.run(found.group_id, user.id, found.role, now()).changes > 0;
      // Wer schon dabei ist, verbraucht nichts.
      if (joins || !found.group_id) {
        db.prepare("UPDATE invitations SET uses_left = uses_left - 1 WHERE token_hash = ?").run(found.token_hash);
      }
      return found;
    },

    /** Nur innerhalb einer Transaktion: bevor ein Konto gelöscht wird. */
    farewell(user) {
      for (const group of mine.all(user.id)) depart(group.id, user.id);
    },

    /**
     * Nur innerhalb einer Transaktion: nachdem ein Konto gesperrt oder wieder freigegeben wurde.
     * Jede Gruppe behält jemanden, der sie verwalten kann.
     */
    settle(userId, blocked) {
      for (const group of mine.all(userId).filter((one) => !one.personal)) {
        promote.run({ group: group.id });
        // Sonst käme mit dem alten Link und einem neuen Konto wieder herein, wer gerade gesperrt wurde.
        if (blocked) removeInvitation.run(group.id);
      }
    },

    of: (user) => ({
      list: () =>
        mine.all(user.id).map(({ personal, ...group }) => ({ ...group, personal: personal === 1, members: people.all(group.id) })),
      /** Wohin ein neuer Eintrag kommt, ohne Angabe in den eigenen Bereich. Wirft, wenn der Nutzer dort nur liest. */
      writable(id) {
        const all = mine.all(user.id);
        const group = all.find((one) => (id ? one.id === id : one.personal));
        if (!group) throw new Problem(404, "Diese Gruppe gibt es nicht.");
        if (group.role === "reader") throw new Problem(403, READ_ONLY);
        return group.id;
      },
      add(name) {
        const id = inTransaction(db, () => create(user, name, false));
        return this.list().find((group) => group.id === id);
      },
      /** Ein neuer Link macht den vorigen ungültig. */
      invite(id, role = "member") {
        owned(user, id);
        if (!["member", "reader"].includes(role)) throw new Problem(400, "Dieses Recht gibt es für einen Link nicht.");
        const code = newCode();
        const until = Date.now() + INVITATION_SPAN;
        inTransaction(db, () => {
          db.prepare("DELETE FROM invitations WHERE expires_at <= ?").run(Date.now());
          removeInvitation.run(id);
          db.prepare("INSERT INTO invitations (token_hash, group_id, uses_left, expires_at, role) VALUES (?, ?, ?, ?, ?)").run(
            fingerprint(code), id, INVITATION_USES, until, role,
          );
        });
        return { code, until };
      },
      revoke(id) {
        owned(user, id);
        removeInvitation.run(id);
      },
      setRole(id, userId, role) {
        owned(user, id);
        if (!["owner", "member", "reader"].includes(role)) throw new Problem(400, "Dieses Recht gibt es nicht.");
        if (!membership.get(id, userId)) throw new Problem(404, "Dieses Mitglied gibt es nicht.");
        inTransaction(db, () => {
          changeRole.run(role, id, userId);
          if (!managed.get({ group: id })) throw new Problem(409, "Mindestens eine Person muss die Gruppe verwalten.");
        });
      },
      /** Sich selbst nimmt jeder heraus, andere nur, wer die Gruppe verwaltet. */
      remove(id, userId) {
        if (userId !== user.id || membership.get(id, user.id)?.personal !== 0) owned(user, id);
        if (!membership.get(id, userId)) throw new Problem(404, "Dieses Mitglied gibt es nicht.");
        inTransaction(db, () => {
          depart(id, userId);
          // Sonst käme mit dem alten Link wieder herein, wer gerade entfernt wurde.
          if (userId !== user.id) removeInvitation.run(id);
        });
      },
      join: (code) => inTransaction(db, () => {
        const found = look(code);
        if (!found.group_id) throw new Problem(400, "Dieser Link ist für ein neues Konto. Melde dich dafür zuerst ab.");
        groups.accept(user, code);
        return { group: found.group_id };
      }),
    }),
  };
  return groups;
}
