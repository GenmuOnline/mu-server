# Differences from 1.02i

Whenever the new server does something different on purpose, it is recorded here, with the test that shows it.

| What 1.02i does | What the new one does | Why | Test |
|---|---|---|---|
| On an invalid header or length, keeps the connection and drops or logs what it read | Closes the connection | A client sending garbage is not worth serving, and the original's tolerance is how one bad packet confuses the stream | `split::tests::rejects_an_unknown_header`, `rejects_a_length_shorter_than_its_header`, `rejects_more_than_the_maximum_without_waiting_for_the_bytes` |

