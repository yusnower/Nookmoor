# Reporting a vulnerability

Please [report a vulnerability privately on GitHub](https://github.com/yusnower/Nookmoor/security/advisories/new). Use public issues for ordinary bugs and feature requests.

Include the affected version or commit, operating system, agent and adapter versions, whether the issue occurs in the browser preview or desktop app, and the impact. Share minimal reproduction steps with a disposable project and synthetic data.

Do not attach application data files, CLI credentials, tokens, full session transcripts or unredacted screenshots. If an agent is involved, indicate whether you used a task card, bot chat or general chat.

## Permission model

Desktop tasks automatically grant requested ACP permissions, preferring longer-lived approval where available. Chat prompts only appear when the agent requests a decision. Agents run as local processes, and the configured project directory does not limit filesystem access. Run unfamiliar projects in an isolated environment without personal credentials.
