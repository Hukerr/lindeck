<script lang="ts">
  interface Props {
    markdown: string;
  }

  let { markdown }: Props = $props();

  type InlineToken =
    | { kind: "text"; text: string }
    | { kind: "bold"; text: string }
    | { kind: "code"; text: string };

  type Block =
    | { kind: "h2"; text: string }
    | { kind: "h3"; text: string }
    | { kind: "bullet"; tokens: InlineToken[]; indent: number }
    | { kind: "hr" }
    | { kind: "p"; tokens: InlineToken[] };

  function parseInline(raw: string): InlineToken[] {
    const out: InlineToken[] = [];
    const re = /(\*\*[^*]+\*\*|`[^`]+`)/g;
    let last = 0;
    let m: RegExpExecArray | null;
    while ((m = re.exec(raw)) !== null) {
      if (m.index > last) {
        out.push({ kind: "text", text: raw.slice(last, m.index) });
      }
      const seg = m[0];
      if (seg.startsWith("**") && seg.endsWith("**")) {
        out.push({ kind: "bold", text: seg.slice(2, -2) });
      } else if (seg.startsWith("`") && seg.endsWith("`")) {
        out.push({ kind: "code", text: seg.slice(1, -1) });
      }
      last = m.index + seg.length;
    }
    if (last < raw.length) {
      out.push({ kind: "text", text: raw.slice(last) });
    }
    return out;
  }

  let blocks = $derived.by((): Block[] => {
    const src = (markdown ?? "").replace(/\r\n/g, "\n").trim();
    if (!src) return [];
    const result: Block[] = [];
    for (const rawLine of src.split("\n")) {
      const trimmed = rawLine.trim();
      if (!trimmed) continue;
      if (/^---+$/.test(trimmed)) {
        result.push({ kind: "hr" });
      } else if (trimmed.startsWith("### ")) {
        result.push({ kind: "h3", text: trimmed.slice(4).trim() });
      } else if (trimmed.startsWith("## ")) {
        result.push({ kind: "h2", text: trimmed.slice(3).trim() });
      } else if (/^[-*]\s+/.test(trimmed)) {
        const leadingSpaces = rawLine.match(/^(\s*)/)?.[1].length ?? 0;
        const body = trimmed.replace(/^[-*]\s+/, "");
        result.push({
          kind: "bullet",
          tokens: parseInline(body),
          indent: leadingSpaces >= 2 ? 1 : 0,
        });
      } else {
        result.push({ kind: "p", tokens: parseInline(trimmed) });
      }
    }
    return result;
  });
</script>

{#if blocks.length === 0}
  <p class="text-sm text-ink-muted leading-relaxed">
    该版本暂未附带详细更新说明，可直接点击按钮安全更新。
  </p>
{:else}
  <div class="space-y-2.5 text-sm leading-[1.7] text-ink-body select-text">
    {#each blocks as block}
      {#if block.kind === "h2"}
        <h4 class="text-base font-bold text-ink pt-1 first:pt-0 tracking-tight">
          {block.text}
        </h4>
      {:else if block.kind === "h3"}
        <h5 class="text-sm font-semibold text-accent pt-1.5 first:pt-0 tracking-tight">
          {block.text}
        </h5>
      {:else if block.kind === "hr"}
        <hr class="border-border/70 my-2" />
      {:else if block.kind === "bullet"}
        <div class="flex items-start gap-2.5 {block.indent > 0 ? 'pl-5' : ''}">
          <span
            class="mt-[0.6em] h-1.5 w-1.5 rounded-full shrink-0 {block.indent > 0
              ? 'bg-ink-subtle'
              : 'bg-accent'}"
          ></span>
          <p class="min-w-0 flex-1">
            {#each block.tokens as tok}
              {#if tok.kind === "bold"}
                <strong class="font-semibold text-ink">{tok.text}</strong>
              {:else if tok.kind === "code"}
                <code
                  class="mx-0.5 rounded-md bg-panel-alt border border-border px-1.5 py-0.5 font-mono text-xs text-ink"
                >{tok.text}</code>
              {:else}
                {tok.text}
              {/if}
            {/each}
          </p>
        </div>
      {:else}
        <p>
          {#each block.tokens as tok}
            {#if tok.kind === "bold"}
              <strong class="font-semibold text-ink">{tok.text}</strong>
            {:else if tok.kind === "code"}
              <code
                class="mx-0.5 rounded-md bg-panel-alt border border-border px-1.5 py-0.5 font-mono text-xs text-ink"
              >{tok.text}</code>
            {:else}
              {tok.text}
            {/if}
          {/each}
        </p>
      {/if}
    {/each}
  </div>
{/if}
