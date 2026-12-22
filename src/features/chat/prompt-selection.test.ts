import { describe, expect, it } from "vitest";
import type { CompiledPrompt, PromptSummary } from "../../types/domain";
import { chatMessagesWithSystemPrompt, promptIds, promptLabel, rememberedPrompt, userPromptOnly } from "./prompt-selection";

const prompt: PromptSummary = {
  profileId: "profile-1",
  stableName: "Reviewer",
  collection: "Coding",
  pinned: true,
  latestVersionId: "version-2",
  latestVersion: 2,
  description: null,
  tags: ["review"],
  sourcePath: null,
  createdAt: "2026-07-15T00:00:00Z",
  updatedAt: "2026-07-15T00:00:00Z",
};

describe("prompt selection", () => {
  const composed: CompiledPrompt = {
    versionId: "base-1",
    content: "Base\n\nProject\n\nMemory",
    estimatedTokens: 6,
    approximate: true,
    layers: [
      { kind: "user", name: "Reviewer", version: 1, versionId: "base-1", content: "Base", estimatedTokens: 1 },
      { kind: "project", name: "Project", version: 2, versionId: "project-2", content: "Project", estimatedTokens: 2 },
      { kind: "memory", name: "Notes", version: 3, versionId: "memory-3", content: "Memory", estimatedTokens: 2 },
    ],
  };

  it("keeps all immutable IDs while submitting exactly one system message", () => {
    expect(promptIds(composed)).toEqual({
      promptVersionId: "base-1", projectVersionId: "project-2", memoryVersionId: "memory-3",
    });
    expect(promptLabel(composed)).toBe("Reviewer v1 +2");
    expect(chatMessagesWithSystemPrompt(composed.content, [], "Hi")).toEqual([
      { role: "system", content: "Base\n\nProject\n\nMemory" }, { role: "user", content: "Hi" },
    ]);
  });

  it("starts a fresh chat without project or memory text and leaves history intact", () => {
    const next = userPromptOnly(composed);
    expect(promptIds(next)).toEqual({ promptVersionId: "base-1", projectVersionId: null, memoryVersionId: null });
    expect(next?.content).toBe("Base");
    expect(next?.estimatedTokens).toBe(1);
    expect(composed.layers).toHaveLength(3);
  });

  it("handles optional layers without a user prompt", () => {
    const project = { ...composed, versionId: null, layers: [composed.layers[1]], content: "Project" };
    expect(promptIds(project)).toEqual({ promptVersionId: null, projectVersionId: "project-2", memoryVersionId: null });
    expect(userPromptOnly(project)).toBeNull();
    expect(promptLabel(project)).toBe("Project v2");
  });

  it("restores only an available immutable version", () => {
    expect(rememberedPrompt([prompt], "version-2")).toEqual(prompt);
    expect(rememberedPrompt([prompt], "version-1")).toBeNull();
  });

  it("places the system prompt before conversation history", () => {
    expect(chatMessagesWithSystemPrompt(
      "Review precisely.",
      [{ role: "user", content: "Earlier" }, { role: "assistant", content: "Answer" }],
      "Now inspect this",
    )).toEqual([
      { role: "system", content: "Review precisely." },
      { role: "user", content: "Earlier" },
      { role: "assistant", content: "Answer" },
      { role: "user", content: "Now inspect this" },
    ]);
  });

  it("does not invent a system layer for the default option", () => {
    expect(chatMessagesWithSystemPrompt(null, [], "Hello")).toEqual([
      { role: "user", content: "Hello" },
    ]);
  });
});
