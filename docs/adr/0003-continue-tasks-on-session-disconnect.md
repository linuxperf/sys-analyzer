# Let Tasks continue across Session disconnects

An Agent Instance keeps running admitted work during a network interruption, while the Controller marks unfinished Tasks `Lost` immediately so operators can see the gap in observability. The original Agent Instance can replace `Lost` with its terminal outcome over its current Session if the Task is still retained. Binding the outcome to the original instance lets an Agent ID be reused without transferring ownership of unfinished work.
