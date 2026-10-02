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

const drafts = new Map<string, ChatDraft>();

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
