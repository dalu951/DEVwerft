// Gruppen teilen sich Einträge. Jedes Konto hat dazu eine Gruppe nur für sich. Hinein kommt nur,
// wer einen gültigen Einladungslink hat.
import { randomUUID } from "node:crypto";
import { inTransaction } from "./db.js";
import { Problem } from "./http.js";
import { HOUR, fingerprint, newCode } from "./links.js";

const INVITATION_SPAN = 7 * 24 * HOUR;
const INVITATION_USES = 20;
const OPERATOR_SPAN = 24 * HOUR;

/** Eine Einladung für genau ein Konto, das die App betreibt. Nur für `server/invite.js`. */
export function inviteOperator(db) {
  const code = newCode();
  db.prepare("INSERT INTO invitations VALUES (?, NULL, 1, ?)").run(fingerprint(code), Date.now() + OPERATOR_SPAN);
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
  const promote = db.prepare(`UPDATE members SET role = 'owner' WHERE group_id = :group
    AND NOT EXISTS (SELECT 1 FROM members WHERE group_id = :group AND role = 'owner')
    AND user_id = (SELECT user_id FROM members WHERE group_id = :group ORDER BY joined_at, user_id LIMIT 1)`);
  const invitation = db.prepare(`SELECT invitations.token_hash, invitations.group_id, groups.name FROM invitations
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

  /** Geht der Letzte, verschwindet die Gruppe. Sonst verwaltet sie, wer am längsten dabei ist. */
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
      const joins = found.group_id && insertMember.run(found.group_id, user.id, "member", now()).changes > 0;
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

    of: (user) => ({
      list: () =>
        mine.all(user.id).map(({ personal, ...group }) => ({ ...group, personal: personal === 1, members: people.all(group.id) })),
      personal: () => mine.all(user.id).find((group) => group.personal).id,
      add(name) {
        const id = inTransaction(db, () => create(user, name, false));
        return this.list().find((group) => group.id === id);
      },
      /** Ein neuer Link macht den vorigen ungültig. */
      invite(id) {
        owned(user, id);
        const code = newCode();
        const until = Date.now() + INVITATION_SPAN;
        inTransaction(db, () => {
          db.prepare("DELETE FROM invitations WHERE expires_at <= ?").run(Date.now());
          removeInvitation.run(id);
          db.prepare("INSERT INTO invitations VALUES (?, ?, ?, ?)").run(fingerprint(code), id, INVITATION_USES, until);
        });
        return { code, until };
      },
      revoke(id) {
        owned(user, id);
        removeInvitation.run(id);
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
