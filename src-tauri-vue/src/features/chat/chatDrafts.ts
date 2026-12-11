import { reactive } from "vue";
import type { TodoSummary } from "../../types/runtime";

/**
 * 当前窗口的聊天草稿：切页可续写，不同宠物不共用输入或失败请求。
 * @author why
 */
interface ChatDraft {
  text: string;
  sending: boolean;
  failedContent: string;
  failedRequestId: string;
  feedback: string;
  fallback: boolean;
  receipts: Record<string, TodoSummary>;
}

const drafts = reactive(new Map<string, ChatDraft>());

// 退出前检查所有宠物，不能只看当前展示的输入框。
export function hasChatExitWork(): boolean {
  return [...drafts.values()].some(draft => Boolean(draft.text || draft.sending || draft.failedContent || draft.failedRequestId));
}

export interface ChatExitDraft {
  petId: string;
  text: string;
  failedContent: string;
  failedRequestId: string;
  sending: boolean;
}

export function listChatExitDrafts(): ChatExitDraft[] {
  return [...drafts.entries()].filter(([, draft]) => Boolean(draft.text || draft.sending || draft.failedContent || draft.failedRequestId))
    .map(([petId, draft]) => ({ petId, text: draft.text, failedContent: draft.failedContent, failedRequestId: draft.failedRequestId, sending: draft.sending }));
}

// 仅在用户确认后清除该窗口的一只宠物的未发送内容；并发变化时不覆盖。
export function discardChatExitDraft(expected: ChatExitDraft): boolean {
  const draft = drafts.get(expected.petId);
  if (!draft || draft.sending || draft.text !== expected.text || draft.failedContent !== expected.failedContent || draft.failedRequestId !== expected.failedRequestId) return false;
  draft.text = ""; draft.failedContent = ""; draft.failedRequestId = ""; draft.feedback = ""; draft.fallback = false;
  return true;
}

export function getChatDraft(petId: string): ChatDraft {
  let draft = drafts.get(petId);
  if (!draft) {
    draft = reactive<ChatDraft>({
      text: "", sending: false, failedContent: "", failedRequestId: "",
      feedback: "", fallback: false, receipts: {},
    });
    drafts.set(petId, draft);
  }
  return draft;
}
