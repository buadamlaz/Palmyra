# Account recovery

Three commands recover access when the web interface cannot. They run in-process against the data directory, need no Palmyra session and have no HTTP equivalent. Their authority is shell access to `/data`.

All three change the database, so they refuse to run while a Palmyra server is using the data directory. Stop the server first, run the command, then start the server again. `--allow-concurrent` is not accepted.

Every run is recorded in the audit log with the actor `operator_cli`.

## Restore administrator access

```sh
palmyra admin recover <user>
```

`<user>` is a user id, an e-mail address or a username, matched in that order and case-insensitively. If one value matches one account's e-mail and another account's username, the e-mail wins. The account must already exist; the command never creates one.

The command makes the account an active Admin:

- promotes it to Admin if it is a regular user;
- reactivates it if it is deactivated;
- clears its login lockout for every client address;
- re-enables password login for the instance if it was disabled: the persisted `password_login_enabled` setting is set back to `true`, which is the only way to turn it back on without a signed-in Admin. An Admin who can still sign in through the identity provider re-enables it from the web interface instead (it needs recent authentication and no provider precondition).

When the account is promoted, every session it had is signed out, so no session created as a regular user gains Admin rights. Running the command on an account that is already an active Admin changes nothing else and is safe to repeat.

```text
Admin recovery completed for user 01996fc4-6a33-7c1e-9d2b-4f1a8e3c5b7d (ada): the account is an active Admin; role changed: yes, reactivated: no, lockout cleared: yes, password login re-enabled: no, sessions revoked: 2.
```

## Reset a password

```sh
palmyra user reset-password <id>
```

`<id>` is the user id, as shown in the Admin user list. E-mail addresses and usernames are not accepted here.

The command replaces the account's password with a new random temporary password and:

- requires the user to choose a new password at the next login;
- signs out every session of the account;
- revokes every trusted device of the account;
- clears the account's login lockout for every client address.

It also works for an account that signs in only through an external identity provider: the account gains a local password. It does not re-enable password login for the instance; use `palmyra admin recover` for that.

The temporary password is printed once, to standard output, after the reset is saved:

```text
Password reset completed for user 01996fc4-6a33-7c1e-9d2b-4f1a8e3c5b7d (ada): revoked 2 session(s) and 1 trusted device(s); lockout cleared: yes.
Temporary password: 3q2-7Vx0bQ9mLk4RtY1wZs8uN5cHjD6eFgA_iPoKlMn
The user must change this password at the next login.
```

Deliver it to the user through a channel you trust. Palmyra stores only its hash, never writes it to a log, and cannot show it again: if it is lost, run the command again. If the command fails, nothing was changed and no password is printed.

## Network settings lock you out

A wrong public URL, local network access turned off or an extra local name removed can leave the browser you use with `421 Misdirected Request`. There are three ways back in; pick the one that fits how Palmyra runs.

### From a container panel (CasaOS, Portainer, Unraid, TrueNAS)

These panels edit the container's environment variables without a terminal. Add the variable, save, and let the panel restart the container:

| Problem | Variable |
|---|---|
| The public URL is wrong | `PALMYRA_BASE_URL=https://files.example.com` (the right address) |
| Local network access was turned off | `PALMYRA_LAN_ACCESS=on` |

While a variable is set it wins over the setting, and the setting is shown locked in Settings > General. Once you are back in and the setting is right, remove the variable and restart again so the setting decides.

### With Docker Compose

```sh
docker compose stop palmyra
docker compose run --rm palmyra admin reset-network
docker compose start palmyra
```

`compose run` uses the service's own environment and volumes. `--rm` removes the one-off container when the command ends.

### With `docker run`

```sh
docker stop palmyra
docker run --rm -v palmyra-data:/data --env-file palmyra.env <image> admin reset-network
docker start palmyra
```

Use the same data volume (`-v`) and environment (`--env-file`, for example S3 settings) as the server container. The image has no shell, so `docker exec` cannot be used; the one-off container runs the command instead.

### What `reset-network` does

```sh
palmyra admin reset-network
```

It puts the network settings back to their defaults: it clears the public URL, turns local network access back on and clears the extra local names. Afterwards open Palmyra on its local address and set the public URL again in Settings > General. `PALMYRA_BASE_URL` and `PALMYRA_LAN_ACCESS`, when set, still win; the output says so. When every value is already at its default nothing is changed and nothing is recorded. The former name `palmyra admin reset-public-url` still works.

```text
Network settings reset: public URL cleared (was https://old.example.com); local network access turned back on. Links use http://localhost:5487 until a public URL is set. Start the server again (for example `docker compose start palmyra`), open it on its local address and set the public URL in Settings > General.
```

Like the other commands here it refuses to run while the server is using the data directory: stop the server first.

## Exit codes

| Code | Meaning |
|---|---|
| 0 | Recovery completed. |
| 2 | The command line is invalid, for example a malformed user id. |
| 67 | No account matches; nothing was changed. |
| 74 | The password was reset but the temporary password could not be written; run the command again. |
| 78 | A Palmyra server is using the data directory; stop it first. |
| 1 | The recovery failed and was rolled back; nothing was changed. |
