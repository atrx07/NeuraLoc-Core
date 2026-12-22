import type { ChatMessageInput, CompiledPrompt, PromptSummary, PromptVersionIds } from "../../types/domain";

export function promptIds(prompt: CompiledPrompt | null): PromptVersionIds {
  return {
    promptVersionId: prompt?.versionId ?? null,
    projectVersionId: prompt?.layers.find((layer) => layer.kind === "project")?.versionId ?? null,
    memoryVersionId: prompt?.layers.find((layer) => layer.kind === "memory")?.versionId ?? null,
  };
}

export function promptLabel(prompt: CompiledPrompt | null): string {
  if (!prompt?.layers.length) return "None";
  const first = prompt.layers[0];
  const extra = prompt.layers.length - 1;
  return `${first.name} v${first.version}${extra ? ` +${extra}` : ""}`;
}

export function userPromptOnly(prompt: CompiledPrompt | null): CompiledPrompt | null {
  const user = prompt?.layers.find((layer) => layer.kind === "user");
  if (!user) return null;
  return { versionId: user.versionId, content: user.content, estimatedTokens: user.estimatedTokens,
    approximate: true, layers: [user] };
}

export function rememberedPrompt(
  prompts: PromptSummary[],
  versionId: string | null,
): PromptSummary | null {
  if (!versionId) return null;
  return prompts.find((prompt) => prompt.latestVersionId === versionId) ?? null;
}

export function chatMessagesWithSystemPrompt(
  systemPrompt: string | null,
  history: ChatMessageInput[],
  userContent: string,
): ChatMessageInput[] {
  const messages: ChatMessageInput[] = [];
  if (systemPrompt) messages.push({ role: "system", content: systemPrompt });
  messages.push(...history, { role: "user", content: userContent });
  return messages;
}
