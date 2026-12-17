/**
 * Namespace `ideas` (and `nav.ideas`) for the English catalog.
 */
export const en_ideas = {
  'nav.ideas': 'Ideas Hub',

  'ideas.title': 'Growth Ideas Hub',
  'ideas.subtitle':
    'AI synthesizes real company evidence from Knowledge Base, Customer Emails, Search Console, SEO Content Plan, and Competitors into content, product/offer, and growth ideas.',
  'ideas.generateButton': '✨ AI Suggest New Ideas',
  'ideas.addManualButton': '+ Add Idea Manually',
  'ideas.loading': 'Loading ideas…',
  'ideas.emptyTitle': 'No ideas saved yet.',
  'ideas.emptyHint':
    'Click "✨ AI Suggest New Ideas" to let your AI team inspect Knowledge Base, Customer Emails, and Search Console and generate evidence-backed ideas.',
  'ideas.emptyFiltered': 'No ideas match your current filters.',

  /* ------------------------------------------------------------- categories */
  'ideas.category.all': 'All categories',
  'ideas.category.content': 'Content Ideas',
  'ideas.category.product_offer': 'Product / Service / Offer',
  'ideas.category.growth_channel': 'Growth & Other Channels',

  /* --------------------------------------------------------------- statuses */
  'ideas.status.all': 'All statuses',
  'ideas.status.new': 'New',
  'ideas.status.approved': 'Approved',
  'ideas.status.in_progress': 'In progress',
  'ideas.status.done': 'Done',
  'ideas.status.archived': 'Archived',

  /* ----------------------------------------------------------------- levels */
  'ideas.level.all': 'Any impact',
  'ideas.level.high': 'High',
  'ideas.level.medium': 'Medium',
  'ideas.level.low': 'Low',
  'ideas.impactLabel': 'Impact: {{level}}',
  'ideas.effortLabel': 'Effort: {{level}}',

  /* -------------------------------------------------------- stats & filters */
  'ideas.stat.total': 'Total ideas',
  'ideas.stat.content': 'Content',
  'ideas.stat.productOffer': 'Product / Offer',
  'ideas.stat.growthChannel': 'Growth & Channels',
  'ideas.stat.approved': 'Approved',
  'ideas.searchPlaceholder': 'Search title, rationale, evidence…',
  'ideas.filterCategory': 'Filter by category',
  'ideas.filterStatus': 'Filter by status',
  'ideas.filterImpact': 'Filter by impact',
  'ideas.clearFilters': 'Clear filters',
  'ideas.loadMore': 'Load more ({{shown}}/{{total}})',

  /* -------------------------------------------------------------- idea card */
  'ideas.card.rationale': 'Evidence-based rationale',
  'ideas.card.evidence': 'Evidence sources',
  'ideas.card.audience': 'Target audience',
  'ideas.card.firstStep': 'First actionable step',
  'ideas.card.generatedBy': 'Suggested by {{role}}',
  'ideas.card.toCampaign': '🎯 Turn into Leader Plan',
  'ideas.card.brainstormDeep': '💬 Brainstorm Deeper',
  'ideas.card.quickDispatch': '🏢 Quick Dispatch Specialist',
  'ideas.card.approve': '✅ Approve',
  'ideas.card.edit': '✏️ Edit',
  'ideas.card.delete': '🗑️ Delete',
  'ideas.card.markDone': 'Mark done',
  'ideas.card.archive': 'Archive',

  /* --------------------------------------------------------- generate modal */
  'ideas.generate.title': 'AI Suggest New Growth Ideas',
  'ideas.generate.description':
    'Market Research (or Leader) will read your Knowledge Base, Customer Emails, Search Console, and SEO Content Plan to propose evidence-backed ideas.',
  'ideas.generate.focusLabel': 'Focus / Priority topic (optional)',
  'ideas.generate.focusPlaceholder':
    'e.g. Increase SME B2B leads, address recurring customer email objections, improve pricing page conversion…',
  'ideas.generate.categoryLabel': 'Idea category',
  'ideas.generate.countLabel': 'Number of ideas',
  'ideas.generate.countOption': '{{count}} ideas',
  'ideas.generate.submit': '✨ Scan Data & Generate',
  'ideas.generate.running': 'Agent is inspecting real company data & synthesizing ideas…',
  'ideas.generate.success': 'Generated {{count}} new ideas via {{role}} (cost {{cost}}).',
  'ideas.generate.error': 'Could not generate ideas with AI.',

  /* --------------------------------------------------------- create / edit */
  'ideas.form.createTitle': 'Add New Idea',
  'ideas.form.editTitle': 'Edit Idea',
  'ideas.form.titleLabel': 'Idea title',
  'ideas.form.titlePlaceholder': 'e.g. Launch 7-day turnkey onboarding package for SMEs',
  'ideas.form.categoryLabel': 'Category',
  'ideas.form.statusLabel': 'Status',
  'ideas.form.impactLabel': 'Expected impact',
  'ideas.form.effortLabel': 'Implementation effort',
  'ideas.form.summaryLabel': 'Summary',
  'ideas.form.summaryPlaceholder': 'Briefly describe what this idea delivers and why it matters.',
  'ideas.form.rationaleLabel': 'Rationale & real evidence',
  'ideas.form.rationalePlaceholder': 'Which KB doc, customer email, GSC query, or competitor gap supports this?',
  'ideas.form.evidenceLabel': 'Evidence sources (one per line)',
  'ideas.form.evidencePlaceholder': '00-cong-ty/company.md\nGSC: query ...\nEmail: customer inquiry ...',
  'ideas.form.audienceLabel': 'Target audience',
  'ideas.form.audiencePlaceholder': 'e.g. Retail SME owners with 10-50 staff',
  'ideas.form.firstStepLabel': 'First step',
  'ideas.form.firstStepPlaceholder': 'e.g. Draft outlines for 3 comparison articles',
  'ideas.form.briefLabel': 'Suggested Leader brief (optional)',
  'ideas.form.briefPlaceholder': 'Objective, KPI, scope, deadline, budget, constraints…',
  'ideas.form.created': 'Saved new idea to the Ideas Hub.',
  'ideas.form.updated': 'Idea updated.',
  'ideas.form.errorSave': 'Could not save the idea.',

  /* ---------------------------------------------------------- quick dispatch */
  'ideas.dispatch.title': 'Quick Dispatch to Specialist Agent',
  'ideas.dispatch.description':
    'Create and immediately run a single specialist task from this idea in AI Office without running a full campaign workflow.',
  'ideas.dispatch.roleLabel': 'Assign specialist',
  'ideas.dispatch.taskTitleLabel': 'Task title',
  'ideas.dispatch.briefLabel': 'Brief & expected deliverable',
  'ideas.dispatch.submit': '🚀 Dispatch Now',
  'ideas.dispatch.success': 'Dispatched task to {{role}}. Open Tasks or AI Office to monitor progress.',
  'ideas.dispatch.error': 'Could not dispatch task to specialist.',

  /* -------------------------------------------------------- delete & perms */
  'ideas.delete.title': 'Delete Idea',
  'ideas.delete.confirm': 'Are you sure you want to delete “{{title}}”? This cannot be undone.',
  'ideas.delete.success': 'Idea deleted.',
  'ideas.delete.error': 'Could not delete idea.',
  'ideas.loadError': 'Could not load the Ideas Hub.',
  'ideas.readOnlyHint': 'Your current role has read-only access to the Ideas Hub.',
  'ideas.handoffCampaignTitle': 'Turn this idea into a campaign plan with the Leader:',
  'ideas.handoffBrainstormTitle': 'Let us brainstorm deeper on this idea (check real company data and recommend the sharpest execution angle):',
} as const
