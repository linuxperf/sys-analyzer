# Deliver Task Results once on success

The Agent sends the terminal outcome in one message, including a bounded Task Result for `Succeeded` only. It makes one immediate attempt to enqueue the report on its current Session. A Session that cannot accept a terminal report closes so the Controller can mark unfinished Tasks `Lost`. This keeps the protocol and result storage simple at the cost of live output, diagnostic output from failed Tasks, and results that finish when delivery is unavailable.
