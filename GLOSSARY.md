# sys-analyzer

Operators inspect live process state and run ad hoc diagnostics on Linux hosts from a central service.

## Language

### Fleet

**Controller**

The central service that tracks **Agents** and their **Tasks** and receives **Task Results**.

**Agent**

A diagnostic endpoint on a Linux host, identified by an **Agent ID**.

**Agent ID**

The operator-facing identifier of an **Agent**. A replacement **Agent Instance** can use the same identity after the **Agent** goes **Offline**.

**Agent Instance**

A single running Agent process. It can open successive **Sessions** and owns the **Tasks** admitted during those Sessions.

**Session**

The connection an **Agent Instance** opens to the **Controller** for its **Agent ID**.

**Online**

An **Agent** with a current **Session**.

**Offline**

A known **Agent** with no current **Session**.

### Diagnostics

**Task**

One operator-requested diagnostic assigned to an **Agent Instance** under an **Agent ID**.

**Lost**

A **Task** state recorded when the **Controller** loses contact with the **Agent Instance** before learning the outcome. A report from the original **Agent Instance** may resolve it to a final outcome.

**Shell Task**

A **Task** that runs an operator-supplied shell command on an **Agent**.

**Process Snapshot Task**

A **Task** that inspects one Linux process chosen by PID.

**Task Result**

The **Shell Output** or **Process Snapshot** of a successful **Task**.

**Shell Output**

The separately captured standard output and standard error of a successful **Shell Task**.

**Process Snapshot**

A capture of one process's identity and the available **Snapshot Fields** from a **Process Snapshot Task**.

**Snapshot Field**

A selectable group of process attributes in a **Process Snapshot**, such as memory usage or open file descriptors.
