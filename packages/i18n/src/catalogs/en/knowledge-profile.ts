/**
 * `knowledgeProfile` namespace for the English catalog.
 *
 * Powers the Project Knowledge Profile screen (`/ho-so-kien-thuc`), enabling
 * managers to inspect current project knowledge, audit AI-synthesized digests,
 * simulate live agent retrieval, and fix inaccurate content inline.
 */
export const en_knowledgeProfile = {
  'knowledgeProfile.title': 'Project Knowledge Profile',
  'knowledgeProfile.subtitle':
    'A complete view of what this project currently knows across all 6 pillars, an AI-synthesized digest with citations, and a live retrieval simulator to catch and fix inaccuracies fast.',
  'knowledgeProfile.loading': 'Loading project knowledge profile…',
  'knowledgeProfile.openLibrary': 'Manage & Upload Files',
  'knowledgeProfile.addKnowledge': 'Add knowledge',
  'knowledgeProfile.generateDigest': 'Generate AI digest',
  'knowledgeProfile.refreshDigest': 'Refresh AI digest',
  'knowledgeProfile.generatingDigest': 'AI is reading & synthesizing project knowledge…',
  'knowledgeProfile.digestGenerated': 'Project knowledge digest updated.',
  'knowledgeProfile.digestError': 'Could not generate AI knowledge digest.',
  'knowledgeProfile.linkFromKnowledge': 'Open Knowledge Profile',

  // KPIs
  'knowledgeProfile.kpi.coverage': 'Pillar coverage',
  'knowledgeProfile.kpi.coverageValue': '{{covered}}/{{total}} pillars',
  'knowledgeProfile.kpi.coverageHint': '{{percent}}% of knowledge pillars have searchable data',
  'knowledgeProfile.kpi.readyDocs': 'AI-ready documents',
  'knowledgeProfile.kpi.readyHint': '{{sections}} sections · {{chunks}} chunks · ~{{tokens}} tokens',
  'knowledgeProfile.kpi.attention': 'Needs attention',
  'knowledgeProfile.kpi.attentionHint': 'Classification failed, missing vectors, or older than {{days}} days',
  'knowledgeProfile.kpi.attentionClean': 'All knowledge documents are healthy',
  'knowledgeProfile.kpi.agentDocs': 'AI Agent authored',
  'knowledgeProfile.kpi.agentDocsHint': 'Knowledge written by agents via kb_write — click to audit',
  'knowledgeProfile.kpi.images': 'Analyzed product images',
  'knowledgeProfile.kpi.imagesHint': '{{ready}}/{{total}} images have AI vision descriptions',

  // Provenance summary chips
  'knowledgeProfile.source.all': 'All sources',
  'knowledgeProfile.source.upload': 'Uploaded files',
  'knowledgeProfile.source.manual': 'Manual Markdown',
  'knowledgeProfile.source.agent': 'AI Agent written',
  'knowledgeProfile.source.seed': 'Seed / system',
  'knowledgeProfile.source.agentBy': 'Agent: {{role}}',

  // Health statuses
  'knowledgeProfile.health.all': 'All statuses',
  'knowledgeProfile.health.ready': 'Ready (Vector + Keyword)',
  'knowledgeProfile.health.keyword_only': 'Keyword only (no vectors)',
  'knowledgeProfile.health.processing': 'Classifying',
  'knowledgeProfile.health.failed': 'Classification failed',
  'knowledgeProfile.health.empty': 'Empty content',
  'knowledgeProfile.health.stale': 'Older than {{days}} days',
  'knowledgeProfile.health.staleOnly': 'Stale only (> {{days}} days)',

  // Coverage statuses
  'knowledgeProfile.coverage.rich': 'Well covered',
  'knowledgeProfile.coverage.partial': 'Thin coverage',
  'knowledgeProfile.coverage.empty': 'Empty',
  'knowledgeProfile.pillarsTitle': '6-Pillar Knowledge Coverage Map',
  'knowledgeProfile.pillarsHint': 'Click any pillar to inspect every knowledge document and section inside it.',
  'knowledgeProfile.pillarMeta': '{{items}} items · ~{{tokens}} tokens',
  'knowledgeProfile.pillarReaders': '{{n}} readers',
  'knowledgeProfile.pillarUpdated': 'Updated {{time}}',
  'knowledgeProfile.pillarNoData': 'No searchable data yet',

  // Health Alerts
  'knowledgeProfile.alertsTitle': 'Items requiring manager attention',
  'knowledgeProfile.alert.emptyCategories': 'Empty knowledge pillars: {{categories}}.',
  'knowledgeProfile.alert.failedDocs': '{{n}} documents failed auto-classification and are invisible to AI search.',
  'knowledgeProfile.alert.emptyContent': '{{n}} documents have no extracted text content yet.',
  'knowledgeProfile.alert.unembedded': '{{n}} documents lack semantic embeddings (keyword match only).',
  'knowledgeProfile.alert.staleDocs': '{{n}} documents have not been updated in over {{days}} days — review for accuracy.',
  'knowledgeProfile.alert.fillGap': 'Add now',
  'knowledgeProfile.alert.filterStale': 'View stale docs',
  'knowledgeProfile.alert.filterFailed': 'View failed docs',
  'knowledgeProfile.alert.goReindex': 'Open Knowledge Base to reindex',

  // Tabs
  'knowledgeProfile.tab.explorer': 'Current Knowledge ({{n}})',
  'knowledgeProfile.tab.digest': 'AI Knowledge Digest',
  'knowledgeProfile.tab.simulator': 'Test AI Retrieval',

  // Explorer
  'knowledgeProfile.explorer.searchPlaceholder': 'Filter by title, path, tag, heading, or text snippet…',
  'knowledgeProfile.explorer.allCategories': 'All pillars',
  'knowledgeProfile.explorer.productImagesTab': 'Product images ({{n}})',
  'knowledgeProfile.explorer.emptyProject': 'This project has no knowledge yet. Add knowledge directly or upload files in the Knowledge Base.',
  'knowledgeProfile.explorer.noMatch': 'No knowledge items match the active filters.',
  'knowledgeProfile.explorer.clearFilters': 'Clear filters',
  'knowledgeProfile.explorer.readersLabel': 'Agent readers:',
  'knowledgeProfile.explorer.writersLabel': 'Agent writers:',
  'knowledgeProfile.explorer.noAgents': 'No agents granted',
  'knowledgeProfile.explorer.sectionOf': 'Extracted from file: {{file}}',
  'knowledgeProfile.explorer.confidenceAi': 'AI classified ({{percent}}%)',
  'knowledgeProfile.explorer.confidenceManual': 'Manually assigned',
  'knowledgeProfile.explorer.expandContent': 'Read full content',
  'knowledgeProfile.explorer.collapseContent': 'Collapse',
  'knowledgeProfile.explorer.truncatedNotice': 'Showing first {{shown}} of {{total}} characters. Click “Edit content” to inspect and edit the full text.',
  'knowledgeProfile.explorer.editContent': 'Edit content',
  'knowledgeProfile.explorer.editSection': 'Change category / tags',
  'knowledgeProfile.explorer.hideSectionEdit': 'Hide section editor',
  'knowledgeProfile.explorer.saveSection': 'Save section',
  'knowledgeProfile.explorer.sectionUpdated': 'Section category and tags updated.',
  'knowledgeProfile.explorer.retryClassify': 'Retry classification',
  'knowledgeProfile.explorer.retryingClassify': 'Re-queued document classification.',
  'knowledgeProfile.explorer.addForCategory': 'Add to this pillar',
  'knowledgeProfile.explorer.imagesTitle': 'Product Image Knowledge ({{n}})',
  'knowledgeProfile.explorer.imagesHint': 'Product metadata and vision descriptions AI uses when selecting visuals for marketing content.',
  'knowledgeProfile.explorer.editImage': 'Edit image metadata',
  'knowledgeProfile.explorer.noImageDesc': 'No AI vision description yet.',

  // AI Digest
  'knowledgeProfile.digest.emptyTitle': 'No AI Knowledge Digest generated yet',
  'knowledgeProfile.digest.emptyDesc':
    'AI will audit all current documents, classified sections, and product images to produce a concise 6-pillar brief with clickable source citations, cross-document conflicts, and priority data gaps.',
  'knowledgeProfile.digest.staleWarning':
    'The knowledge base changed after this digest was generated. Click “Refresh AI digest” to sync the summary.',
  'knowledgeProfile.digest.metaLine': 'Synthesized from {{docs}} documents on {{time}} · Model: {{model}}',
  'knowledgeProfile.digest.summaryTitle': 'Executive Knowledge Summary',
  'knowledgeProfile.digest.conflictsTitle': 'Detected Conflicts & Inconsistencies ({{n}})',
  'knowledgeProfile.digest.noConflicts': 'No material contradictions detected across current documents.',
  'knowledgeProfile.digest.gapsTitle': 'Recommended Knowledge Gaps to Fill ({{n}})',
  'knowledgeProfile.digest.noGaps': 'No critical knowledge gaps flagged.',
  'knowledgeProfile.digest.pillarsTitle': 'Verified Key Facts by Pillar',
  'knowledgeProfile.digest.noFacts': 'No key facts extracted for this pillar yet.',
  'knowledgeProfile.digest.openSource': 'Open & edit source',
  'knowledgeProfile.digest.deletedSource': 'Document no longer exists',
  'knowledgeProfile.digest.addFromGap': 'Add this knowledge',
  'knowledgeProfile.severity.high': 'High',
  'knowledgeProfile.severity.medium': 'Medium',
  'knowledgeProfile.severity.low': 'Low',

  // Retrieval Simulator
  'knowledgeProfile.sim.title': 'Simulate What AI Agents Actually Retrieve',
  'knowledgeProfile.sim.subtitle':
    'Runs the exact same hybrid FTS5 + semantic vector RRF search engine used by the kb_search tool to verify what facts agents see.',
  'knowledgeProfile.sim.queryPlaceholder': 'Enter a test question or keyword (e.g. pricing, brand positioning, 2027 KPIs)…',
  'knowledgeProfile.sim.agentLabel': 'Read permission scope (ACL)',
  'knowledgeProfile.sim.allCategories': 'All 6 categories (Full scope)',
  'knowledgeProfile.sim.topKLabel': 'Top results',
  'knowledgeProfile.sim.runButton': 'Run retrieval test',
  'knowledgeProfile.sim.running': 'Searching…',
  'knowledgeProfile.sim.allowedScope': 'Permitted categories:',
  'knowledgeProfile.sim.noAccess': 'This role currently has no read permissions on any knowledge category.',
  'knowledgeProfile.sim.emptyPrompt': 'Enter a question or keyword above to inspect the exact chunks AI agents will retrieve.',
  'knowledgeProfile.sim.noHits': 'No matching knowledge chunks found within the selected ACL scope.',
  'knowledgeProfile.sim.resultsSummary': 'Found {{n}} matching chunks (embedding model: {{model}}).',
  'knowledgeProfile.sim.score': 'RRF score: {{score}}',
  'knowledgeProfile.sim.lexicalRank': 'Keyword #{{rank}}',
  'knowledgeProfile.sim.vectorRank': 'Semantic #{{rank}}',
  'knowledgeProfile.sim.fixSource': 'Edit source document',

  // Inline Edit & Create Dialogs
  'knowledgeProfile.edit.title': 'Quick-Edit Knowledge',
  'knowledgeProfile.edit.loading': 'Loading full document content…',
  'knowledgeProfile.edit.uploadBanner':
    'Editing extracted text for uploaded file “{{name}}”. The original file remains intact for download; saving updates the live knowledge AI retrieves immediately.',
  'knowledgeProfile.edit.reclassifyLabel': 'Re-run AI section classification after saving (leave unchecked to index edited text immediately)',
  'knowledgeProfile.edit.titleLabel': 'Document title',
  'knowledgeProfile.edit.categoryLabel': 'Primary category',
  'knowledgeProfile.edit.tagsLabel': 'Tags (comma-separated)',
  'knowledgeProfile.edit.contentLabel': 'Markdown content (read by AI agents)',
  'knowledgeProfile.edit.previewLabel': 'Live preview',
  'knowledgeProfile.edit.saveSuccess': 'Changes saved and AI search index refreshed.',
  'knowledgeProfile.edit.saveError': 'Could not save document changes.',

  'knowledgeProfile.create.title': 'Quick-Add Knowledge Document',
  'knowledgeProfile.create.pathLabel': 'Document path',
  'knowledgeProfile.create.pathHint': 'Auto-suggested from category and title, e.g. 20-thi-truong/competitor-profile.md',
  'knowledgeProfile.create.saveSuccess': 'Added new document to the project knowledge base.',

  'knowledgeProfile.delete.title': 'Delete knowledge document?',
  'knowledgeProfile.delete.description':
    'Delete “{{title}}”? All indexed chunks and embeddings for this document will be permanently removed.',
  'knowledgeProfile.delete.confirm': 'Delete document',
  'knowledgeProfile.delete.success': 'Deleted “{{title}}”.',
  'knowledgeProfile.viewerHint': 'Your account has Viewer access: you can inspect knowledge and run retrieval tests, but editing is disabled.',
} as const
