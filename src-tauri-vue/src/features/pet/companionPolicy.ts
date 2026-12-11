/** Tk 本地陪伴规则：按时段与陪伴时长选句，并避开近期重复。@author why */
export function chooseCompanionPhrase(hour: number, sessionMinutes: number, quietMinutes: number, level: number, recent: string[]): string {
  const phrases = ["主人，我在这里。", "肩膀放松一点吧。", "记得喝口水。", "我在桌边，陪你慢慢做。"];
  if (hour >= 5 && hour < 11) phrases.push("早上好，今天也一起慢慢来。", "新的一天，先伸个懒腰吧。");
  else if (hour < 18 && hour >= 11) phrases.push("忙完这一小段，看看窗外吧。", "下午也记得照顾好自己。");
  else if (hour >= 18 && hour < 23) phrases.push("一天辛苦了，坐下来歇一会儿吧。", "晚上好，我还在这里陪你。");
  else phrases.push("已经很晚了，记得早点休息。", "困了就去睡吧，我会安静待着。");
  if (sessionMinutes >= 20) phrases.push("看看远处，让眼睛歇一会儿。");
  if (sessionMinutes >= 45) phrases.push("坐了一阵了，站起来走两步吧。");
  if (sessionMinutes >= 90) phrases.push("陪你忙了好一会儿，给自己留一点休息时间吧。");
  if (quietMinutes >= 20) phrases.push("不用一直说话，我也会陪在这里。");
  if (level >= 3) phrases.push("又一起度过了一小段时间。", "你忙你的，想起我时叫一声就好。");
  const fresh = phrases.filter(phrase => !recent.includes(phrase));
  const pool = fresh.length ? fresh : phrases;
  return pool[Math.floor(Math.random() * pool.length)]!;
}

export function idleActionCandidates(actions: Array<{ id: string; playable: boolean }>, selected: string[]): string[] {
  return actions.filter(action => action.playable && selected.includes(action.id)
    && action.id !== "idle" && !action.id.startsWith("running")
    && !action.id.startsWith("chase-butterfly")).map(action => action.id);
}
