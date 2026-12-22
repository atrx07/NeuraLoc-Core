import { describe, expect, it } from "vitest";
import type { ConversationMessage, ConversationSummary } from "../../types/domain";
import {
  conversationMaxOutputTokens,
  generationHistory,
  localMessagesFromConversation,
  readHistoryPage,
  restoreConversation,
  retryPlan,
} from "./conversation-history";

const summary: ConversationSummary = {
  id: "conversation-1",
  title: "Persistence",
  modelId: "model-1",
  modelName: "Qwen 4B",
  promptVersionId: null,
  promptName: null,
  promptVersion: null,
  contextStrategy: "full_history",
  pinned: false,
  messageCount: 2,
  sourceConversationId: null,
  branchMessageId: null,
  createdAt: "2026-07-15T00:00:00Z",
  updatedAt: "2026-07-15T00:00:01Z",
};

function message(overrides: Partial<ConversationMessage>): ConversationMessage {
  return {
    id: "message-1",
    conversationId: "conversation-1",
    parentId: null,
    sourceMessageId: null,
    role: "user",
    content: "Hello",
    state: "complete",
    jobId: null,
    tokenCount: null,
    usage: null,
    context: null,
    terminalReason: null,
    position: 1,
    createdAt: "2026-07-15T00:00:00Z",
    updatedAt: "2026-07-15T00:00:00Z",
    ...overrides,
  };
}

describe("conversation history", () => {
  it("pages filtered summaries without dropping the lookahead or offering an empty next page", async () => {
    const rows = Array.from({ length: 100 }, (_, i) => ({ ...summary, id: String(i) }));
    const list = async (query: string, limit: number, offset: number) => {
      expect(query).toBe("Qwen");
      expect(limit).toBe(51);
      return rows.slice(offset, offset + limit);
    };
    const first = await readHistoryPage("Qwen", 0, list);
    const second = await readHistoryPage("Qwen", 1, list);
    expect(first.hasNext).toBe(true);
    expect(second.hasNext).toBe(false);
    expect([...first.conversations, ...second.conversations]).toEqual(rows);
  });

  it("stops at the native offset bound even when more summaries exist", async () => {
    const page = await readHistoryPage("", 2000, async (_, limit, offset) => {
      expect(offset).toBe(100_000);
      return Array(limit).fill(summary);
    });
    expect(page.hasNext).toBe(false);
  });

  it("restores the last chat by ID independently of the displayed summaries", async () => {
    const detail = { conversation: { ...summary, id: "older", projectVersionId: null, memoryVersionId: null, generationSettings: {} }, messages: [] };
    expect(await restoreConversation("older", async (id) => {
      expect(id).toBe("older");
      return detail;
    })).toEqual(detail);
  });

  it("ignores a deleted chat but surfaces storage errors", async () => {
    expect(await restoreConversation("deleted", async () => {
      throw { code: "conversation_not_found" };
    })).toBeNull();
    await expect(restoreConversation("unavailable", async () => {
      throw new Error("database unavailable");
    })).rejects.toThrow("database unavailable");
  });

  it("orders stored messages and maps interrupted drafts explicitly", () => {
    const restored = localMessagesFromConversation([
      message({
        id: "assistant-1",
        role: "assistant",
        content: "Partial output",
        state: "interrupted",
        terminalReason: "application_restarted",
        position: 2,
      }),
      message({ id: "user-1", position: 1 }),
    ]);
    expect(restored.map((item) => item.id)).toEqual(["user-1", "assistant-1"]);
    expect(restored[1].state).toBe("interrupted");
    expect(restored[1].content).toBe("Partial output");
    expect(generationHistory(restored)).toEqual([{ role: "user", content: "Hello" }]);
    expect(retryPlan(restored, "assistant-1")).toEqual({ content: "Hello", branchThroughMessageId: null });
    expect(restored[1].terminalReason).toBe("application_restarted");
  });

  it("excludes non-complete assistant turns from the next inference history", () => {
    const restored = localMessagesFromConversation([
      message({ id: "user-1", position: 1 }),
      message({ id: "assistant-1", role: "assistant", content: "Done", position: 2 }),
      message({ id: "user-2", content: "Again", position: 3 }),
      message({
        id: "assistant-2",
        role: "assistant",
        content: "Partial",
        state: "cancelled",
        position: 4,
      }),
    ]);
    expect(generationHistory(restored)).toEqual([
      { role: "user", content: "Hello" },
      { role: "assistant", content: "Done" },
      { role: "user", content: "Again" },
    ]);
  });

  it("plans first-turn and later retries without mutating the original path", () => {
    const firstTurn = localMessagesFromConversation([
      message({ id: "user-1", position: 1 }),
      message({ id: "assistant-1", role: "assistant", content: "First", position: 2 }),
    ]);
    expect(retryPlan(firstTurn, "assistant-1")).toEqual({
      content: "Hello",
      branchThroughMessageId: null,
    });

    const laterTurn = [
      ...firstTurn,
      { ...firstTurn[0], id: "user-2", content: "Try again" },
      { ...firstTurn[1], id: "assistant-2", content: "Second" },
    ];
    expect(retryPlan(laterTurn, "assistant-2")).toEqual({
      content: "Try again",
      branchThroughMessageId: "assistant-1",
    });
    expect(retryPlan(laterTurn, "user-2")).toBeNull();
  });

  it("restores only bounded persisted output-token settings", () => {
    expect(conversationMaxOutputTokens({ maxOutputTokens: 768 })).toBe(768);
    expect(conversationMaxOutputTokens({ maxOutputTokens: 0 })).toBe(1024);
    expect(conversationMaxOutputTokens({ maxOutputTokens: "768" })).toBe(1024);
  });
});
