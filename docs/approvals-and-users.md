# Approval, users and permissions

A design. All four parts of the order of work below are built.

## Approval

A version published over HTTP, from Studio or any other client, waits until it is
accepted in the admin screens (the server's page or Server Manager), unless
auto-approve is on.

| State | Can be rendered | Can be made active |
| --- | --- | --- |
| Draft | By its version number, as now | No |
| Pending | Only as a preview by an approver | No |
| Approved | Yes | Yes |
| Rejected | No | No |

- Accepting a version makes it the active one.
- Rejecting takes a reason. The version number stays used: publish a new one.
- Until a newer version is accepted, the active one keeps rendering.
- **Preview:** an approver renders a pending version to PDF, with the example
  request filled in and editable.
- Whoever may publish can fetch a waiting version's example request and query
  data, as for a draft, so that it can be designed against.

**Auto-approve** is a server setting, off by default, that each report can
override: as the server, on or off. With it on, publishing works as it does now.

Whoever published a version may accept it, if they have the approve permission.

## Versions

Every published version is kept, rejected ones included, and none can be
deleted. **Make active** goes back to any approved version, as it does today.
Drafts can still be published over.

The history shows who published, accepted, rejected and activated each version,
when, and the reason for a rejection.

## Permissions

| Permission | Allows |
| --- | --- |
| Read | Listing reports, rendering, running jobs |
| Write | Publishing |
| Approve | Accepting, rejecting, previewing, making a version active |
| Admin | Everything, with users, tokens and settings |

**Tokens** (today's keys) are given any of read, write and approve when made.
Admin tokens are still made only on the server's machine.

**Users** sign in with a username and password and have one role:

| Role | Read | Write | Approve | Admin |
| --- | --- | --- | --- | --- |
| Viewer | ✓ | | | |
| Publisher | ✓ | ✓ | | |
| Approver | ✓ | | ✓ | |
| Admin | ✓ | ✓ | ✓ | ✓ |

The admin screens show only what the signed-in user or token may do. Studio's
Publish dialog takes either a token or a username and password.

## Passwords and sign-in

- Accounts are kept on the server. Passwords are stored as Argon2id hashes.
- The first admin is made on the server's machine with
  `typesmith-server user create`, which asks for the password; it is never given
  on the command line.
- Signing in gives a session that ends after 12 hours, on sign-out, or when the
  user is disabled or their password changes.
- A password has at least 8 characters.
- After 5 wrong passwords, that username waits a minute.
- A signed-in user can change their own password. Their other sign-ins end.
- **Admin users are made and changed only on the server's machine**, as admin
  keys are. The screens make and change viewers, publishers and approvers.
- The server speaks plain HTTP. Put HTTPS in front of it for use from another
  computer.

## What changes for an existing server

- Versions already published count as approved.
- `render` keys become read; `publish` keys read and write; `admin` keys all.
- **Publishing no longer goes live at once** until auto-approve is turned on or
  the version is accepted.
- `typesmith-server template publish`, run on the server's machine, is approved
  at once: whoever can run it controls the server already.

## Order of work

1. Approval states, auto-approve and token permissions in the server and API.
2. Admin screens: waiting list, preview, accept, reject, history.
3. Users, roles and password sign-in, on the server and in the screens.
4. Studio: publish with a token or a password, and show that a version is
   waiting.

Email or other notice that something is waiting is not part of this.

## API

All under `Authorization: Bearer <key>`. A published version's answer has
`state`: `pending`, `approved` or `draft`.

| Request | Needs | What it does |
| --- | --- | --- |
| `GET /api/v1/admin/pending` | approve | What waits, the longest first |
| `POST …/templates/{name}/preview` | approve | `{"version", "data" or "params"}`; returns a PDF |
| `POST …/templates/{name}/approve` | approve | `{"version"}`; it becomes active |
| `POST …/templates/{name}/reject` | approve | `{"version", "reason"}` |
| `POST …/templates/{name}/activate`, `rollback`, `tags` | approve | As before |
| `GET …/templates`, `…/templates/{name}` | read or approve | Versions, with their state and history |
| `GET /api/v1/admin/auto-approve` | admin | The server's setting and each report's own |
| `PUT /api/v1/admin/auto-approve` | admin | `{"template"?, "enabled": true, false or null}`; at once |
| `POST /api/v1/admin/keys` | admin | `{"permissions": ["read", "write", "approve"], "name"}` |

`typesmith-server key create` takes `--read`, `--write`, `--approve` or
`--admin`; `--publish` still gives read and write.

## In the admin screens

The server's page and Server Manager share these.

- **Approvals** lists what waits, the longest first, with the count beside it in
  the menu. The count is brought up to date when a page is opened.
- A version's own page, reached from Approvals or from the report's versions, has
  **Accept** and **Reject**, a preview, and its history. The preview starts from
  the example request, which can be edited, and saves the PDF.
- A report's page sets its own auto-approve; Settings sets the server's.

Sign in with a username and password, or with a key. The menu shows only what
may be done: **Users** for admins, and **Account**, to change one's own password,
for users.

## Users on the server's machine

```
typesmith-server user create <name> --role <viewer|publisher|approver|admin>
typesmith-server user list
typesmith-server user password <name>
typesmith-server user role <name> <role>
typesmith-server user disable <name>
typesmith-server user enable <name>
```

At a terminal the password is asked for twice and not shown. Otherwise one line is
read from standard input.

## Signing in over HTTP

| Request | What it does |
| --- | --- |
| `POST /api/v1/session` | `{"user", "password"}`; returns `token`, used as a key is |
| `GET /api/v1/session` | Who a key or token is, and its permissions |
| `DELETE /api/v1/session` | Signs out |
| `POST /api/v1/session/password` | `{"old", "new"}` |
| `GET`, `POST /api/v1/admin/users` | Admin: list, or add `{"name", "password", "role"}` |
| `PATCH /api/v1/admin/users/{name}` | Admin: any of `role`, `password`, `disabled` |

## In Studio

Publish takes a username and password, or a key. With a password, each request
signs in, does its work and signs out; the password is kept only until Studio
closes. A version that must be approved is shown as **Sent for approval**.
