/**
 * Namespace `chat` cho catalog tiếng Anh.
 *
 * Tách riêng một file cho mỗi màn hình vì lý do phối hợp: nhiều người cùng bổ sung
 * chuỗi dịch, và nếu tất cả sửa chung một file thì mỗi lần gộp là một lần xung đột.
 * Một file một màn hình làm cho phạm vi sửa của mỗi người là rời nhau.
 *
 * Khoá trong file này PHẢI có tiền tố `chat.` để không đụng namespace khác.
 */
export const en_chat = {
  'chat.composerLabel': 'Message to Leader',
  'chat.composerHint': 'Enter to send · Shift+Enter for a new line',
  'chat.sending': 'Sending message',
  'chat.addFiles': 'Attach files',
  'chat.attachments': 'Attachments',
  'chat.attachmentFormats': 'File formats and limits',
  'chat.attachmentHint': 'Paste images with Ctrl+V or drop files · PDF, DOCX, TXT, MD, CSV, JSON, PNG, JPG, WebP · Up to 5 files, 10 MiB each (images 5 MiB), 20 MiB total.',
  'chat.attachmentUploading': 'Uploading and reading…',
  'chat.removeAttachment': 'Remove {{name}}',
  'chat.openAttachment': 'Open / download original',
  'chat.attachmentsAnalyzed': 'Leader has analyzed the attachments.',
  'chat.attachmentsCount': 'Attach up to 5 files per message.',
  'chat.attachmentsType': 'Supported: PDF, DOCX, TXT, MD, CSV, JSON and PNG, JPG, WebP images.',
  'chat.attachmentsSize': 'Files must be non-empty and at most 10 MiB; images at most 5 MiB.',
  'chat.attachmentsTotal': 'Attachments must not exceed 20 MiB in total.',
  /* -------------------------------------------------------- screen frame */
  'chat.loadingList': 'Loading conversations…',
  'chat.conversations': 'Conversations',
  'chat.newConversation': 'Start a new conversation',
  'chat.newConversationTitle': 'New conversation',
  // The conversation list now opens on demand, so it has its own open and close buttons.
  'chat.listConversations': 'Conversation list',
  'chat.closeList': 'Close list',
  // This line must name the button that actually exists. It used to say "Press +", but the "+"
  // button was replaced by "Start a new conversation" — pointing at something that is not there
  // sends people looking for a control that does not exist.
  'chat.emptyList': 'No conversations yet. Press "Start a new conversation" to begin.',
  'chat.listMeta': '{{phase}} · {{date}}',
  'chat.chooseConversation': 'Choose or start a conversation to begin.',
  'chat.emptyChat':
    'Describe your marketing goal. The Leader keeps asking until there is enough information to plan.',
  'chat.metaLine': 'Phase {{phase}} · cost {{cost}} · {{runs}} runs',
  'chat.authorYou': 'You',
  'chat.authorSystem': 'System',
  'chat.placeholder': 'e.g. Plan November content for Sapa POS, target 50 leads',
  'chat.send': 'Send',

  /* ------------------------------------ the three irreversible actions */
  'chat.plan': 'Plan',
  'chat.planHint': 'The Leader splits the agreed brief into tasks',
  'chat.run': 'Run plan',
  'chat.runNeedsPlan': 'Plan first',
  'chat.runHint': 'Specialist agents start working',
  'chat.report': 'Write report',
  'chat.reportHint': 'Compile the final report',

  /* ------------------------------------------------------- brief status */
  'chat.briefMissingPrefix': 'The Leader needs more information before planning. Still missing:',
  'chat.briefMissingSuffix': '. Answer the Leader’s questions in the box below.',
  'chat.briefMissingUnknown': 'not determined',
  'chat.briefCompleteHint': 'Enough information to plan. Press “Plan” above.',
  'chat.leaderNeedsMore': 'The Leader needs: {{fields}}',
  'chat.briefField.objective': 'Objective',
  'chat.briefField.kpi': 'KPI',
  'chat.briefField.scope': 'Scope',
  'chat.briefField.deadline': 'Deadline',
  'chat.briefField.budget': 'Budget',
  'chat.briefField.constraints': 'Constraints',

  /* ---------------------------------------------------------- plan table */
  'chat.planTitle': 'Plan',
  'chat.viewPlan': 'View plan ({{count}})',
  'chat.viewPlanHint': 'Open the task list in a dialog',
  'chat.planSubtitle': 'Open the Tasks tab to see each task in detail.',
  'chat.tableTask': 'Task',
  'chat.tableSpecialist': 'Specialist',
  'chat.tableDependsOn': 'Depends on',

  /* ------------------------------------------------------ action results */
  'chat.planCreated': 'Planned {{count}} tasks. Press “Run plan” so the team can start.',
  'chat.runFinished': 'The team finished the plan. Open the Tasks tab for per-task details.',
  'chat.reportCreated': 'Report created (artifact {{artifactId}}).',

  /* --------------------------------------------------------------- errors */
  'chat.errorLoadList': 'Could not load conversations.',
  'chat.errorLoadConversation': 'Could not load the conversation.',
  'chat.errorCreateConversation': 'Could not create the conversation.',
  'chat.errorSendMessage': 'Could not send the message.',
  'chat.errorStep': 'Could not run this step.',
  'chat.rename': 'Rename',
  'chat.renameTitle': 'Rename conversation',
  'chat.renameLabel': 'Conversation title',
  'chat.renameSuccess': 'Conversation renamed.',
  'chat.delete': 'Delete conversation',
  'chat.deleteTitle': 'Delete conversation',
  'chat.deleteConfirm': 'Are you sure you want to delete conversation “{{title}}”? All messages and attachments in this conversation will be permanently deleted.',
  'chat.deleteTasksOption': 'Delete tasks related to this conversation',
  'chat.deleteTasksOptionHint': 'If unchecked, planned tasks will be kept in the task list.',
  'chat.deleteSuccess': 'Conversation deleted.',
  'chat.errorDeleteConversation': 'Could not delete conversation.',
  'chat.errorUpdateConversation': 'Could not rename conversation.',

  /* ------------------------------------------------------ SSE event log */
  'chat.event.leaderThinking': '🎯 Leader is analyzing the request…',
  'chat.event.leaderReplied': '🎯 Leader replied.',
  'chat.event.planCreated': '🗂️ Created a plan with {{count}} tasks.',
  'chat.event.agentStarted': '▶️ {{role}} started: {{title}}',
  'chat.event.toolCalled': '🔧 {{role}} called {{tool}}',
  'chat.event.toolCalledFailed': '🔧 {{role}} called {{tool}} (error)',
  'chat.event.taskUpdated': '📌 {{title}} → {{status}}',
  'chat.event.taskUpdatedReason': '📌 {{title}} → {{status}}: {{reason}}',
  'chat.event.artifactCreated': '📄 New artifact available.',
  'chat.event.agentMessage': '💬 {{from}} → {{to}} ({{kind}})',
  'chat.event.reviewPassed': '🔍 Quality review: passed',
  'chat.event.reviewNeedsFix': '🔍 Quality review: needs changes',
  'chat.event.reportCreated': '📊 The final report is ready.',
  'chat.event.briefComplete': '✅ The brief now has all required fields.',
  'chat.event.briefIncomplete': '❓ The brief still needs more information.',
  'chat.event.warning': '⚠️ {{message}}',
  'chat.event.systemWarning': 'The system raised a warning.',

  /* --------------------------------------------------- option picker */
  'chat.scrollToLatest': 'Jump to latest',
  'chat.exclusiveTag': "won't do",
  'chat.questionCount': 'Questions: {{count}}',
  'chat.sendAnswers': 'Send answers',
  'chat.skipAnswers': 'Skip, I will answer in my own words',
  'chat.skipAnswersMessage': "I'll answer in my own words.",
  'chat.answersSent': 'You answered this question.',
  'chat.answersRequired': 'Pick at least one option or write your own note to send.',
  'chat.startFirst': 'Start a new conversation',
  'chat.planNeedsBrief': 'Complete all 6 Brief fields before generating a plan.',
  'chat.briefProgress': 'Brief progress: {{done}}/{{total}} fields',
  'chat.openTasks': 'Open Tasks →',
  'chat.openWorkflow': 'Live Workflow →',
  'chat.cardDismissed': 'Switched to free-text reply in the message composer below.',

  /* -------------------------------------------- brainstorm / consult mode */
  'chat.mode.label': 'Leader conversation mode',
  'chat.mode.campaign': '🎯 Campaign Plan',
  'chat.mode.brainstorm': '💡 Brainstorm / Consult',
  'chat.mode.campaignHint': 'Lock all 6 Brief fields, then plan and dispatch the team',
  'chat.mode.brainstormHint': 'Discuss freely: Leader reads real data and consults specialists without requiring the 6-field Brief',
  'chat.brainstormEmpty':
    'Brainstorm / Consultation mode is active. Ask freely about content, product/offer ideas, or growth strategy — the Leader will inspect your Knowledge Base, Customer Emails, Search Console, and consult specialists.',
  'chat.brainstormPrompt1':
    'Based on our Knowledge Base, Search Console, and customer emails, suggest 5 content ideas and 3 new product/offer ideas.',
  'chat.brainstormPrompt2':
    'What recurring questions are customers asking in recent emails, and what content or offer would help convert them faster?',
  'chat.brainstormPrompt3':
    'Consult Market Research and SEO to find 3 underserved competitor gaps we can win this quarter.',
  'chat.brainstormReplied': 'Leader replied in Brainstorm / Consultation mode.',
  'chat.brainstormBadge': '💡 Brainstorm',
  'chat.brainstormConsulted': 'Consulted: {{roles}}',
  'chat.brainstormToolCalls': 'Checked {{count}} data lookups',
  'chat.saveAsIdea': '💾 Save as Idea',
  'chat.saveIdeaTitle': 'Save Reply to Ideas Hub',
  'chat.saveIdeaSaved': 'Saved to the Ideas Hub (/y-tuong).',
  'chat.saveIdeaError': 'Could not save the idea.',
  'chat.openIdeasHub': 'Open Ideas Hub →',
} as const
