# Working on Metrognome

## Permissions and workflow

- Default to discussion and planning. Implement code only when the user explicitly asks. Carry out authorized documentation work directly. The user handles all Git operations. Never run Git commands.
- Preserve system volume, mute state and routing. Never unmute, raise volume or play sound. Agents may run offline tests and read-only output enumeration. The user performs all live playback and listening tests.
- When interacting with Cloudflare, use the cf CLI unless the project has a Wrangler configuration file.
- Read the [documentation index](docs/README.md) and the relevant design first. Follow the latest user instructions. Call out conflicts between design and decisions. Review suggestions and early ideas do not constitute approved requirements.

## Language

- Communicate with the maintainer in Chinese, including progress updates and handoffs in chat.
- Maintain English and Simplified Chinese versions of the root README and substantial user-facing guides that the maintainer reviews and edits. Use the base filename for English and a `.zh-CN.md` sibling for Chinese. Link both ways and update both in the same change.
- Write other Markdown, engineering decisions, reviews, test reports and agent-to-agent handoffs in English. Use English for code comments, API docs and identifiers. Preserve historical originals. UI and CLI localization are separate work.

## Collaboration

- Agree on ownership, file boundaries and an integrator before concurrent work. Avoid simultaneous edits to the same file. Re-read files changed by others and preserve unrelated edits.
- Treat the original brainstorming file and private reviews as optional local records. Do not edit the original without explicit permission or link public docs to local-only material. Reviewers default to read-only. When authorized, add a numbered review under `docs/reviews/<topic>/`. Preserve older reviews. The integrator incorporates agreed changes into the current design.
- Derive timing expectations independently of the implementation. Distinguish offline results, hardware results and open hypotheses. Offline tests cannot establish device or DAW compatibility.
- At handoff, summarize changed files, decisions, open questions, evidence and next steps. Use chat for small changes to avoid duplicate records.