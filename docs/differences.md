# Differences from 1.02i

Whenever the new server does something different on purpose, it is recorded here, with the test that shows it.

| What 1.02i does | What the new one does | Why | Test |
|---|---|---|---|
| On an invalid header or length, keeps the connection and drops or logs what it read | Closes the connection | A client sending garbage is not worth serving, and the original's tolerance is how one bad packet confuses the stream | `split::tests::rejects_an_unknown_header`, `rejects_a_length_shorter_than_its_header`, `rejects_more_than_the_maximum_without_waiting_for_the_bytes` |

| Answers `01`, `06` and `07` (other ways to ask the launcher version), `F4 04` and `F5 00` | Does not read them: `read_request` gives `None` and the session ignores them | The 1.02i client never sends them | `login::tests::does_not_read_the_forms_the_1_02i_client_never_sends` |
| With every world off, disconnects the client | Sends the list with the worlds shown as closed | The player sees why nothing can be chosen instead of a dropped connection | `directory::tests::a_closed_world_is_listed_as_closed` |
| Can stay "busy" forever when the JoinServer stops answering | Has no such state: a world is open, full or closed, as the configuration says | The old GameServer and JoinServer are not used | `directory::tests::a_full_or_closed_world_gives_no_address` |
