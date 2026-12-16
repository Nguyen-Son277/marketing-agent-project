/**
 * Namespace `tasks` cho catalog tiếng Anh.
 *
 * Tách riêng một file cho mỗi màn hình vì lý do phối hợp: nhiều người cùng bổ sung
 * chuỗi dịch, và nếu tất cả sửa chung một file thì mỗi lần gộp là một lần xung đột.
 * Một file một màn hình làm cho phạm vi sửa của mỗi người là rời nhau.
 *
 * Khoá trong file này PHẢI có tiền tố `tasks.` để không đụng namespace khác.
 */
export const en_tasks = {
  /* --------------------------------------------------------- screen frame */
  'tasks.subtitle': 'Each column is a status. Click a card to see details and approve right here.',
  'tasks.loadingList': 'Loading tasks…',
  'tasks.loadingDetail': 'Loading details…',
  'tasks.empty':
    'No tasks yet. Open “Chat with the Leader”, describe a goal, then let the Leader plan and assign the work.',
  'tasks.unassigned': 'Unassigned',
  'tasks.revisionCount': 'Revised {{count}} times',

  /* ------------------------------------------------------------- priority */
  'tasks.priorityHighest': 'Priority {{priority}} · highest',
  'tasks.priorityHigh': 'Priority {{priority}} · high',
  'tasks.priorityMedium': 'Priority {{priority}} · medium',
  'tasks.priorityLow': 'Priority {{priority}} · low',

  /* -------------------------------------------------------- task details */
  'tasks.detailTitle': 'Task details: {{title}}',
  'tasks.detailTitlePlain': 'Task details',
  'tasks.metaCreatedUpdated': 'Created {{created}} · Updated {{updated}}',
  'tasks.metaDeadlineSuffix': ' · Due {{deadline}}',
  'tasks.result': 'Result',
  'tasks.dependsOn': 'Depends on',
  'tasks.blocks': 'Waiting on this task',
  'tasks.artifacts': 'Artifact ({{count}})',
  'tasks.agentMessages': 'Agent messages ({{count}})',
  'tasks.timeline': 'Event timeline',
  'tasks.approval': 'Approval',

  /* -------------------------------------------------------- empty states */
  'tasks.noBrief': 'No brief yet.',
  'tasks.deliverable': 'Deliverable: {{spec}}',
  'tasks.noResult': 'The agent has not submitted a result for this task yet.',
  'tasks.noDependencies': 'No dependencies.',
  'tasks.noBlocks': 'Blocks nothing.',
  'tasks.noArtifacts': 'No artifacts created yet.',
  'tasks.filePath': 'File: {{path}}',
  'tasks.noAttachment': 'No attached content.',
  'tasks.noAgentMessages': 'The agents have not exchanged anything about this task yet.',
  'tasks.noEvents': 'No events recorded yet.',

  /* ------------------------------------------------------------- approval */
  'tasks.noteHint':
    'The note is optional, but strongly recommended when requesting changes so the agent knows what to fix.',
  'tasks.notePlaceholder': 'e.g. the budget section does not match the agreed KPI.',
  'tasks.approve': 'Approve',
  'tasks.requestChanges': 'Request changes',
  'tasks.requestChangesAndRerun': 'Request changes & Re-run',
  'tasks.runTask': 'Run / Re-run task',
  'tasks.runQueued': 'Queued re-run for task “{{title}}”. Refresh shortly to inspect the updated output.',
  'tasks.errorRun': 'Could not run the task.',
  'tasks.openChat': 'Open Chat with the Leader →',
  'tasks.cancelTask': 'Cancel task',
  'tasks.decisionApproved': 'Approved task “{{title}}”.',
  'tasks.decisionChangesRequested': 'Requested changes to task “{{title}}”.',
  'tasks.decisionCancelled': 'Cancelled task “{{title}}”.',
  'tasks.terminalNotice': 'This task is “{{status}}”, so no review actions remain.',
  'tasks.errorReview': 'Could not submit the review decision.',

  /* ------------------------------------------------ tabs, filters & live */
  'tasks.tab.review': 'Needs review',
  'tasks.tab.kanban': 'Kanban board',
  'tasks.tab.workflow': 'Live workflow (DAG)',
  'tasks.searchPlaceholder': 'Search tasks by title or brief…',
  'tasks.filterAllAgents': 'All agents',
  'tasks.filterAllStatuses': 'All statuses',
  'tasks.showEmptyColumns': 'Show empty columns',
  'tasks.reviewEmpty': 'No tasks are waiting for review, blocked, or failed.',
  'tasks.liveConnected': 'Live updates connected',
  'tasks.noMatches': 'No tasks match the current filters.',

  /* --------------------------------------- inter-agent Q&A & blocked reply */
  'tasks.blockedPromptTitle': 'The agent needs your input to continue',
  'tasks.blockedPromptHint':
    'The Leader checked the Knowledge Base and brief, but this information is not available yet. Enter your answer below to resume the task.',
  'tasks.blockedAnswerPlaceholder':
    'Provide the missing details, numbers, or decision (e.g. monthly budget cap $1,500, focus on SMB segment)…',
  'tasks.resumeDownstreamLabel': 'Automatically resume dependent downstream tasks once this task finishes',
  'tasks.sendAnswerAndResume': 'Send info & Resume',
  'tasks.answerRequired': 'Please enter your answer before submitting to the agent.',
  'tasks.answerQueued': 'Sent your clarification and queued “{{title}}” to resume.',
  'tasks.answerQueuedWithDownstream':
    'Sent your clarification for “{{title}}”. Once completed, {{count}} dependent downstream task(s) will resume automatically.',
  'tasks.senderUser': 'You (User)',
  'tasks.messageKind.request': 'Inquiry',
  'tasks.messageKind.reply': 'Reply',
  'tasks.messageKind.blocker': 'Blocker / Missing info',
  'tasks.messageKind.handoff': 'Handoff',
} as const
