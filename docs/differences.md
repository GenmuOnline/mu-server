# Differences from 1.02i

Whenever the new server does something different on purpose, it is recorded here, with the test that shows it.

| What 1.02i does | What the new one does | Why | Test |
|---|---|---|---|
| On an invalid header or length, keeps the connection and drops or logs what it read | Closes the connection | A client sending garbage is not worth serving, and the original's tolerance is how one bad packet confuses the stream | `split::tests::rejects_an_unknown_header`, `rejects_a_length_shorter_than_its_header`, `rejects_more_than_the_maximum_without_waiting_for_the_bytes` |

| Answers `01`, `06` and `07` (other ways to ask the launcher version), `F4 04` and `F5 00` | Does not read them: `read_request` gives `None` and the session ignores them | The 1.02i client never sends them | `login::tests::does_not_read_the_forms_the_1_02i_client_never_sends` |
| With every world off, disconnects the client | Sends the list with the worlds shown as closed | The player sees why nothing can be chosen instead of a dropped connection | `directory::tests::a_closed_world_is_listed_as_closed` |
| Can stay "busy" forever when the JoinServer stops answering | Has no such state: a world is open, full or closed, as the configuration says | The old GameServer and JoinServer are not used | `directory::tests::a_full_or_closed_world_gives_no_address` |
| Sends a byte in each list entry that nobody reads: one recording has 1 there and the other has 0 | Always sends 0 | It is uninitialized memory in the original, so it carries no information (*inferred*) | `conversation::recorded::gives_the_bytes_the_original_gave` ignores that byte |
| Waits for the first request as long as for any other: 3 minutes | Closes after 30 seconds if the client never asks for something the server answers | A connection that never asks only takes a place | `limits::a_connection_that_never_asks_is_closed_after_30_seconds` |
| A request for a world that is off or unknown gets no answer | Same, and it does not renew the idle limit | The original's "busy" answer does not exist here | `limits::an_unavailable_world_does_not_renew_the_idle_limit` |
| Answers launcher version `0.97.01` and others with the FTP user and password; orders `10` and `11` work without a key | Closes the connection on another version; ignores `10` and `11` | The original hands out credentials and lets anyone reload or dump its table | `conversation::closes_on_another_launcher_version`, `conversation::ignores_an_order_it_does_not_answer_and_keeps_the_connection` |
| One closed connection kills a worker thread; two and it stops answering | Every connection is its own task; closing any number changes nothing | The original's defect | `limits::the_server_keeps_accepting_after_closing_many` |
