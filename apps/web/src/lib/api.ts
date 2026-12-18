/**
 * Typed HTTP client for the web application.
 *
 * Centralizes session cookie forwarding, `Accept-Language` propagation, JSON
 * error envelope parsing into {@link ApiError}, and 401 unauthorized handling
 * so individual screens never duplicate transport boilerplate.
 */
import { readLocale } from "./locale-store.ts";
import type {
  AdminUsersResponse,
  AgencyResponse,
  ArtifactView,
  ClarificationAnswer,
  CompanyMembersResponse,
  CompanySummary,
  CompanyRole,
  ConversationDetailResponse,
  ConversationView,
  CostsResponse,
  CreateModelBody,
  CreateProviderBody,
  CreateProviderKeyBody,
  DashboardResponse,
  CampaignLoopResponse,
  AutomationPolicyView,
  CampaignView,
  AudienceView,
  DiagramResponse,
  ErrorEnvelope,
  FetchModelsResponse,
  ImportModelsBody,
  ImportModelsResponse,
  IntegrationTestResponse,
  IntegrationView,
  IntegrationsResponse,
  KnowledgeResponse,
  KnowledgeDocumentView,
  KnowledgeDigestResponse,
  KnowledgeProfileResponse,
  KnowledgeSearchResponse,
  KnowledgeSimilarDocView,
  ModelOptionView,
  ModelRouteView,
  ProviderKeyView,
  ProviderView,
  LimitsView,
  MeResponse,
  MessageView,
  ProviderTestResponse,
  ProvidersResponse,
  PurgeModelsResponse,
  ReindexResponse,
  RespondTaskBody,
  RespondTaskResponse,
  ReviewTaskResponse,
  RunConversationAsyncResponse,
  RunTaskResponse,
  RunView,
  SendMessageResponse,
  SheetProposalMutationResponse,
  SheetProposalsListResponse,
  SystemStatusResponse,
  TaskDetailResponse,
  TaskListResponse,
  TeamMemberView,
  TeamResponse,
  UpdateProviderBody,
  UpdateProviderKeyBody,
  UpdateTeamMemberBody,
  UpsertIntegrationBody,
  UpsertRouteBody,
  WorkflowSnapshotResponse,
  ChatAttachmentView,
  WordpressSiteView,
  WordpressJobView,
  WordpressJobInput,
  WordpressResourceItem,
  OfficeOverviewResponse,
  OfficeAgentDeskResponse,
  OfficeTasksResponse,
  OfficeDispatchTaskInput,
  OfficeDispatchTaskResponse,
  OfficeDeskPingResponse,
  CreateMcpTokenBody,
  CreateMcpTokenResponse,
  McpAccessTokenView,
  McpSetupResponse,
  McpTokensResponse,
  GscAnalyticsPayload,
  GscAnalyticsResponse,
  GscConnectionSummary,
  GscDiscoveredSite,
  GscExportKbResponse,
  GscPropertyView,
  GscRangeDays,
  GscStatusResponse,
  GscUrlInspectionResult,
  EmailInboxAnalyzeResponse,
  EmailInboxDetailResponse,
  EmailInboxListResponse,
  EmailInboxReplyResponse,
  EmailInboxStatusResponse,
  EmailInboxSyncResponse,
  InboundEmailIntent,
  InboundEmailSentiment,
  InboundEmailStatus,
  ChatMode,
  CreateIdeaBody,
  GenerateIdeasBody,
  GenerateIdeasResponse,
  GrowthIdeasListResponse,
  GrowthIdeaView,
  IdeaCategory,
  IdeaLevel,
  IdeaStatus,
  UpdateIdeaBody,
} from "@marketing-agent/shared";

export class ApiError extends Error {
  readonly status: number;
  readonly code: string;
  readonly details: unknown;
  /**
   * Optional i18n message key returned by the backend.
   *
   * Retained alongside `fallbackMessage` so the client can re-translate errors
   * if the user changes UI language after the request completes.
   */
  readonly messageKey: string | undefined;
  readonly messageParams: Record<string, string | number> | undefined;
  /** Original message text from the backend used when no catalog translation exists. */
  readonly fallbackMessage: string;

  constructor(
    status: number,
    code: string,
    message: string,
    details?: unknown,
    extras: {
      messageKey?: string;
      messageParams?: Record<string, string | number>;
    } = {},
  ) {
    super(message);
    this.name = "ApiError";
    this.status = status;
    this.code = code;
    this.details = details;
    this.fallbackMessage = message;
    this.messageKey = extras.messageKey;
    this.messageParams = extras.messageParams;
  }

  /** Unauthenticated or expired session. */
  get isUnauthorized(): boolean {
    return this.status === 401;
  }

  /** Missing prerequisite configuration (e.g., an unconnected integration). */
  get needsConfiguration(): boolean {
    return this.code === "needs_configuration";
  }

  /** Access denied for the current user or role. */
  get isForbidden(): boolean {
    return this.status === 403;
  }

  get isNotFound(): boolean {
    return this.status === 404;
  }
}

interface RequestOptions {
  readonly method?: "GET" | "POST" | "PATCH" | "PUT" | "DELETE";
  readonly body?: unknown;
  readonly signal?: AbortSignal;
  /** Allow the caller to handle 401 responses directly (e.g., login screen). */
  readonly allowUnauthorized?: boolean;
}

/** Invoked on HTTP 401 responses so the app can return to the login screen. */
type UnauthorizedHandler = () => void;
let onUnauthorized: UnauthorizedHandler | undefined;
export function setUnauthorizedHandler(
  handler: UnauthorizedHandler | undefined,
): void {
  onUnauthorized = handler;
}

export async function request<T>(
  path: string,
  options: RequestOptions = {},
): Promise<T> {
  // Send the active locale via `Accept-Language` so backend errors are localized;
  // the UI also re-translates using `messageKey` when available.
  const baseHeaders = {
    Accept: "application/json",
    "Accept-Language": readLocale(),
  };
  const isFormData =
    typeof FormData !== "undefined" && options.body instanceof FormData;
  const response = await fetch(path, {
    method: options.method ?? "GET",
    credentials: "same-origin",
    headers:
      options.body === undefined || isFormData
        ? baseHeaders
        : { ...baseHeaders, "Content-Type": "application/json" },
    ...(options.body === undefined
      ? {}
      : {
          body: isFormData
            ? (options.body as FormData)
            : JSON.stringify(options.body),
        }),
    ...(options.signal ? { signal: options.signal } : {}),
  });

  if (response.status === 204) return undefined as T;

  const text = await response.text();
  let payload: unknown;
  try {
    payload = text.length > 0 ? JSON.parse(text) : undefined;
  } catch {
    // A non-JSON response typically indicates a reverse-proxy error page.
    if (!response.ok) {
      throw new ApiError(
        response.status,
        "invalid_response",
        text.slice(0, 300) || "Invalid server response",
      );
    }
    throw new ApiError(
      response.status,
      "invalid_response",
      "Server returned non-JSON data",
    );
  }

  if (!response.ok) {
    const envelope = payload as ErrorEnvelope | undefined;
    const error = envelope?.error;
    if (response.status === 401 && !options.allowUnauthorized)
      onUnauthorized?.();
    throw new ApiError(
      response.status,
      error?.code ?? "unknown",
      error?.message ?? `Request failed (HTTP ${response.status})`,
      error?.details,
      {
        ...(error?.messageKey ? { messageKey: error.messageKey } : {}),
        ...(error?.messageParams ? { messageParams: error.messageParams } : {}),
      },
    );
  }

  return payload as T;
}

/** Classification data added by the file-upload workflow; kept local to the web client. */
export interface ClassificationModelSettings {
  mode: "leader" | "custom";
  modelFk: string | null;
  fallbackModelFks: string[];
}

export interface ClassificationEffectiveModel {
  id: string;
  modelId: string;
  label: string;
  providerId: string;
  providerName: string;
}

export interface ClassificationModelSettingsResponse {
  settings: ClassificationModelSettings;
  effectiveModels: ClassificationEffectiveModel[];
  valid: boolean;
  issues: string[];
  source: "leader" | "custom";
}

export interface ClassificationModelSettingsTestResponse {
  ok: boolean;
  message: string;
  model?: ClassificationEffectiveModel;
}

export interface KnowledgeClassificationFields {
  classificationStatus?: "pending" | "running" | "ready" | "failed";
  classificationError?: string | null;
  categories?: string[];
  sectionCount?: number;
  chunkCount?: number;
  classificationNextAttemptAt?: string | null;
}

export interface KnowledgeSectionView {
  id: string;
  title: string;
  category: string;
  tags: string[];
  confidence: number | null;
  startOffset: number;
  endOffset: number;
  assignmentSource: string;
}

export interface KnowledgeDocumentDetailResponse {
  document: KnowledgeDocumentView & KnowledgeClassificationFields;
  sections?: KnowledgeSectionView[];
}

/** Typed API client covering every backend endpoint. */
export const api = {
  /* ------------------------------------------------------ authentication */

  async register(input: {
    email: string;
    password: string;
    name: string;
  }): Promise<MeResponse> {
    return request<MeResponse>("/api/auth/register", {
      method: "POST",
      body: input,
      allowUnauthorized: true,
    });
  },

  async login(input: { email: string; password: string }): Promise<MeResponse> {
    return request<MeResponse>("/api/auth/login", {
      method: "POST",
      body: input,
      allowUnauthorized: true,
    });
  },

  async logout(): Promise<void> {
    await request<unknown>("/api/auth/logout", { method: "POST" });
  },

  /** Rotate the password and refresh the current session. */
  async changePassword(currentPassword: string, newPassword: string): Promise<MeResponse> {
    return request<MeResponse>('/api/auth/change-password', {
      method: 'POST',
      body: { currentPassword, newPassword },
    })
  },

  async me(): Promise<MeResponse> {
    return request<MeResponse>("/api/auth/me", { allowUnauthorized: true });
  },

  async systemStatus(): Promise<SystemStatusResponse> {
    return request<SystemStatusResponse>("/api/system/status", {
      allowUnauthorized: true,
    });
  },

  async adminUsers(params: {
    status: "pending" | "approved";
    q: string;
    page: number;
  }): Promise<AdminUsersResponse> {
    const query = new URLSearchParams({ ...params, page: String(params.page) });
    return request(`/api/admin/users?${query}`);
  },

  async approveUser(
    userId: string,
  ): Promise<{ user: MeResponse["user"]; changed: boolean }> {
    return request(`/api/admin/users/${encodeURIComponent(userId)}/approve`, {
      method: "POST",
      body: {},
    });
  },

  /* ----------------------------------------------------------- companies */

  async listCompanies(): Promise<{ companies: CompanySummary[] }> {
    return request<{ companies: CompanySummary[] }>("/api/companies");
  },

  async createCompany(input: {
    name: string;
  }): Promise<{ company: CompanySummary; presets: number }> {
    return request("/api/companies", { method: "POST", body: input });
  },

  /**
   * Rename a company's display name while preserving its immutable slug
   * (used for the on-disk knowledge directory and search index keys).
   * Returns the caller's role to avoid an extra lookup.
   */
  async renameCompany(
    companyId: string,
    name: string,
  ): Promise<{ company: CompanySummary; role: CompanyRole }> {
    return request(`/api/companies/${companyId}`, {
      method: "PATCH",
      body: { name },
    });
  },

  async listMembers(companyId: string): Promise<CompanyMembersResponse> {
    return request(`/api/companies/${encodeURIComponent(companyId)}/members`);
  },

  async addMember(
    companyId: string,
    input: { email: string; role: CompanyRole },
  ): Promise<CompanyMembersResponse> {
    return request(`/api/companies/${encodeURIComponent(companyId)}/members`, {
      method: "POST",
      body: input,
    });
  },

  async updateMemberRole(
    companyId: string,
    userId: string,
    role: CompanyRole,
  ): Promise<CompanyMembersResponse> {
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/members/${encodeURIComponent(userId)}`,
      { method: "PATCH", body: { role } },
    );
  },

  async removeMember(
    companyId: string,
    userId: string,
  ): Promise<CompanyMembersResponse> {
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/members/${encodeURIComponent(userId)}`,
      { method: "DELETE" },
    );
  },

  async dashboard(companyId: string): Promise<DashboardResponse> {
    return request(`/api/companies/${companyId}/dashboard`);
  },

  async campaignLoop(companyId: string): Promise<CampaignLoopResponse> {
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/campaign-loop`,
    );
  },

  async agencies(): Promise<{ agencies: AgencyResponse["agency"][] }> {
    return request("/api/agencies");
  },

  async agency(agencyId: string): Promise<AgencyResponse> {
    return request(`/api/agencies/${encodeURIComponent(agencyId)}`);
  },

  async createAgency(name: string): Promise<AgencyResponse> {
    return request("/api/agencies", { method: "POST", body: { name } });
  },

  async automationPolicy(
    companyId: string,
  ): Promise<{ policy: AutomationPolicyView }> {
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/automation-policy`,
    );
  },

  async updateAutomationPolicy(
    companyId: string,
    patch: Partial<AutomationPolicyView>,
  ): Promise<{ policy: AutomationPolicyView }> {
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/automation-policy`,
      { method: "PATCH", body: patch },
    );
  },

  async createCampaign(
    companyId: string,
    input: {
      name: string;
      timezone: string;
      objective?: string | null;
      items: readonly unknown[];
    },
  ): Promise<{ campaign: CampaignView }> {
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/campaigns`,
      { method: "POST", body: input },
    );
  },

  async campaignAction(
    companyId: string,
    campaignId: string,
    action: "activate" | "pause" | "resume",
  ): Promise<{ campaign: CampaignView }> {
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/campaigns/${encodeURIComponent(campaignId)}/${action}`,
      { method: "POST", body: {} },
    );
  },

  async jobAttempts(
    companyId: string,
    jobId: string,
  ): Promise<{
    attempts: {
      id: string;
      attempt: number;
      status: string;
      providerRequestId: string | null;
      error: string | null;
      startedAt: string;
      finishedAt: string | null;
    }[];
  }> {
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/execution-jobs/${encodeURIComponent(jobId)}/attempts`,
    );
  },

  async createAudience(
    companyId: string,
    name: string,
  ): Promise<{ audience: AudienceView }> {
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/audiences`,
      { method: "POST", body: { name } },
    );
  },

  async importAudienceCsv(
    companyId: string,
    audienceId: string,
    input: {
      csv: string;
      source: string;
      consentVersion: string;
      consentAt: string;
    },
  ): Promise<{
    result: { inserted: number; updated: number; skippedUnsubscribed: number };
  }> {
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/audiences/${encodeURIComponent(audienceId)}/import`,
      { method: "POST", body: input },
    );
  },

  /* ---------------------------------------------------------------- team */

  async team(companyId: string): Promise<TeamResponse> {
    return request(`/api/companies/${companyId}/team`);
  },

  async updateTeamMember(
    companyId: string,
    role: string,
    patch: UpdateTeamMemberBody,
  ): Promise<{ member: TeamMemberView }> {
    return request(`/api/companies/${companyId}/team/${role}`, {
      method: "PATCH",
      body: patch,
    });
  },

  /* ------------------------------------------------------ knowledge base */

  async knowledge(
    companyId: string,
    params: { category?: string; q?: string } = {},
  ): Promise<KnowledgeResponse> {
    const search = new URLSearchParams();
    if (params.category) search.set("category", params.category);
    if (params.q) search.set("q", params.q);
    const suffix = search.toString().length > 0 ? `?${search.toString()}` : "";
    return request(`/api/companies/${companyId}/knowledge${suffix}`);
  },

  async upsertKnowledge(
    companyId: string,
    input: {
      path: string;
      title: string;
      category: string;
      tags: string[];
      content: string;
      supersedes?: string[];
    },
  ): Promise<KnowledgeResponse> {
    return request(`/api/companies/${companyId}/knowledge`, {
      method: "POST",
      body: input,
    });
  },

  async uploadKnowledge(
    companyId: string,
    input: {
      file: File;
      category?: string;
      title?: string;
      tags?: string[];
      supersedes?: string[];
    },
  ): Promise<{
    document: KnowledgeDocumentView & KnowledgeClassificationFields;
    job?: unknown;
    duplicate?: boolean;
    warning?: string;
    similarDocuments?: KnowledgeSimilarDocView[];
  }> {
    const form = new FormData();
    form.append("file", input.file);
    if (input.category) form.append("category", input.category);
    if (input.title) form.append("title", input.title);
    if (input.tags) form.append("tags", JSON.stringify(input.tags));
    if (input.supersedes && input.supersedes.length > 0) {
      form.append("supersedes", JSON.stringify(input.supersedes));
    }
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/knowledge/upload`,
      {
        method: "POST",
        body: form,
      },
    );
  },

  /** Upload an image asset to the knowledge library. The server keeps the original
   * binary and returns the same document shape as regular knowledge uploads. */
  async uploadKnowledgeImage(
    companyId: string,
    input: {
      file: File;
      product?: string;
      brand?: string;
      description?: string;
      tags?: string[];
    },
  ): Promise<{
    document: KnowledgeDocumentView;
    job?: unknown;
    duplicate?: boolean;
    warning?: string;
  }> {
    const form = new FormData();
    form.append("file", input.file);
    if (input.product) form.append("product", input.product);
    if (input.brand) form.append("brand", input.brand);
    if (input.description) form.append("description", input.description);
    if (input.tags) form.append("tags", JSON.stringify(input.tags));
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/knowledge/upload`,
      { method: "POST", body: form },
    );
  },

  knowledgeImageUrl(companyId: string, documentId: string): string {
    return `/api/companies/${encodeURIComponent(companyId)}/knowledge/${encodeURIComponent(documentId)}/original`;
  },

  async retryKnowledgeImageAnalysis(
    companyId: string,
    documentId: string,
  ): Promise<{ document: KnowledgeDocumentView; result?: unknown }> {
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/knowledge/${encodeURIComponent(documentId)}/image-analysis`,
      { method: "POST", body: {} },
    );
  },

  async knowledgeDocument(
    companyId: string,
    documentId: string,
  ): Promise<KnowledgeDocumentDetailResponse> {
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/knowledge/${encodeURIComponent(documentId)}`,
    );
  },

  async knowledgeClassification(
    companyId: string,
    documentId: string,
  ): Promise<{ job: unknown }> {
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/knowledge/${encodeURIComponent(documentId)}/classification`,
    );
  },

  async retryKnowledgeClassification(
    companyId: string,
    documentId: string,
  ): Promise<{ job: unknown }> {
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/knowledge/${encodeURIComponent(documentId)}/classification/retry`,
      { method: "POST", body: {} },
    );
  },

  async retryFailedKnowledge(
    companyId: string,
  ): Promise<{ queued: number; processing: number; failed: number }> {
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/knowledge/classification/retry`,
      { method: "POST", body: {} },
    );
  },

  async updateKnowledgeSection(
    companyId: string,
    documentId: string,
    sectionId: string,
    input: { category: string; tags: string[] },
  ): Promise<KnowledgeDocumentDetailResponse> {
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/knowledge/${encodeURIComponent(documentId)}/sections/${encodeURIComponent(sectionId)}`,
      { method: "PATCH", body: input },
    );
  },

  knowledgeDownloadUrl(companyId: string, documentId: string): string {
    return `/api/companies/${encodeURIComponent(companyId)}/knowledge/${encodeURIComponent(documentId)}/download`;
  },

  async updateKnowledgeMetadata(
    companyId: string,
    documentId: string,
    input: { title: string; category?: string; tags: string[] },
  ): Promise<{ document: KnowledgeDocumentView }> {
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/knowledge/${encodeURIComponent(documentId)}`,
      {
        method: "PATCH",
        body: input,
      },
    );
  },

  async updateKnowledgeImageMetadata(
    companyId: string,
    documentId: string,
    input: { product?: string; brand?: string; description?: string; tags?: string[] },
  ): Promise<{ document: KnowledgeDocumentView }> {
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/knowledge/${encodeURIComponent(documentId)}/image-metadata`,
      { method: "PATCH", body: input },
    );
  },

  async deleteKnowledge(companyId: string, documentId: string): Promise<void> {
    await request(`/api/companies/${companyId}/knowledge/${documentId}`, {
      method: "DELETE",
    });
  },

  async reindexKnowledge(
    companyId: string,
    input: { force?: boolean } = {},
  ): Promise<ReindexResponse> {
    return request(`/api/companies/${companyId}/knowledge/reindex`, {
      method: "POST",
      body: input,
    });
  },

  async knowledgeProfile(companyId: string): Promise<KnowledgeProfileResponse> {
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/knowledge/profile`,
    );
  },

  async generateKnowledgeDigest(
    companyId: string,
  ): Promise<KnowledgeDigestResponse> {
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/knowledge/profile/digest`,
      { method: "POST", body: {} },
    );
  },

  async searchKnowledge(
    companyId: string,
    input: {
      query: string;
      agentRole?: string | null;
      categories?: string[];
      topK?: number;
    },
  ): Promise<KnowledgeSearchResponse> {
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/knowledge/search`,
      { method: "POST", body: input },
    );
  },

  async updateKnowledgeContent(
    companyId: string,
    documentId: string,
    input: {
      title?: string;
      category?: string;
      tags?: string[];
      content: string;
      reclassify?: boolean;
      supersedes?: string[];
    },
  ): Promise<KnowledgeDocumentDetailResponse> {
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/knowledge/${encodeURIComponent(documentId)}/content`,
      { method: "PATCH", body: input },
    );
  },

  async setKnowledgeSupersession(
    companyId: string,
    documentId: string,
    supersededBy: string | null,
  ): Promise<{ document: KnowledgeDocumentView }> {
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/knowledge/${encodeURIComponent(documentId)}/supersession`,
      { method: "PATCH", body: { supersededBy } },
    );
  },

  /* ------------------------------------------------------- conversations */

  async conversations(
    companyId: string,
    signal?: AbortSignal,
  ): Promise<{ conversations: ConversationView[] }> {
    return request(`/api/companies/${companyId}/conversations`, { signal });
  },

  async workflow(
    conversationId: string,
    signal?: AbortSignal,
  ): Promise<WorkflowSnapshotResponse> {
    return request(
      `/api/conversations/${encodeURIComponent(conversationId)}/workflow`,
      { signal },
    );
  },

  /**
   * Create a new conversation.
   *
   * Defaults `language` to the active UI locale unless explicitly overridden.
   */
  async createConversation(
    companyId: string,
    title: string,
    language?: "vi" | "en",
  ): Promise<{ conversation: ConversationView }> {
    return request(`/api/companies/${companyId}/conversations`, {
      method: "POST",
      body: { title, language: language ?? readLocale() },
    });
  },

  async conversation(
    conversationId: string,
  ): Promise<ConversationDetailResponse> {
    return request(`/api/conversations/${conversationId}`);
  },

  async updateConversation(
    conversationId: string,
    title: string,
  ): Promise<{ conversation: ConversationView }> {
    return request(`/api/conversations/${encodeURIComponent(conversationId)}`, {
      method: "PATCH",
      body: { title },
    });
  },

  async deleteConversation(
    conversationId: string,
    deleteTasks = false,
  ): Promise<{ deleted: boolean; conversationId: string; deleteTasks: boolean }> {
    return request(
      `/api/conversations/${encodeURIComponent(conversationId)}?deleteTasks=${deleteTasks ? "true" : "false"}`,
      { method: "DELETE" },
    );
  },

  async sendMessage(
    conversationId: string,
    input: {
      content: string;
      mode?: ChatMode;
      autoPlan?: boolean;
      answers?: ClarificationAnswer[];
      attachmentIds?: string[];
    },
  ): Promise<SendMessageResponse> {
    return request(`/api/conversations/${conversationId}/messages`, {
      method: "POST",
      body: input,
    });
  },

  async uploadChatAttachment(
    conversationId: string,
    file: File,
    signal?: AbortSignal,
  ): Promise<{ attachment: ChatAttachmentView }> {
    const form = new FormData();
    form.append("file", file);
    return request(
      `/api/conversations/${encodeURIComponent(conversationId)}/attachments`,
      { method: "POST", body: form, signal },
    );
  },

  async removeChatAttachment(
    conversationId: string,
    attachmentId: string,
  ): Promise<void> {
    return request(
      `/api/conversations/${encodeURIComponent(conversationId)}/attachments/${encodeURIComponent(attachmentId)}`,
      { method: "DELETE" },
    );
  },

  async planConversation(
    conversationId: string,
  ): Promise<{ tasks: { title: string; assigneeRole: string }[] }> {
    return request(`/api/conversations/${conversationId}/plan`, {
      method: "POST",
      body: {},
    });
  },

  async runConversation(
    conversationId: string,
    options?: { async?: boolean },
  ): Promise<RunConversationAsyncResponse | Record<string, unknown>> {
    const query = options?.async ? "?async=true" : "";
    return request(
      `/api/conversations/${encodeURIComponent(conversationId)}/run${query}`,
      {
        method: "POST",
        body: {},
      },
    );
  },

  async reportConversation(
    conversationId: string,
  ): Promise<{ artifactId: string; markdown: string }> {
    return request(`/api/conversations/${conversationId}/report`, {
      method: "POST",
      body: {},
    });
  },

  /* --------------------------------------------------------------- tasks */

  async tasks(companyId: string): Promise<TaskListResponse> {
    return request(`/api/companies/${companyId}/tasks`);
  },

  async task(
    taskId: string,
    signal?: AbortSignal,
  ): Promise<TaskDetailResponse> {
    return request(
      `/api/tasks/${encodeURIComponent(taskId)}`,
      signal ? { signal } : undefined,
    );
  },

  async reviewTask(
    taskId: string,
    input: {
      decision: "approve" | "request_changes" | "cancel";
      note?: string;
    },
  ): Promise<ReviewTaskResponse> {
    return request(`/api/tasks/${taskId}/review`, {
      method: "POST",
      body: input,
    });
  },

  async runTask(taskId: string): Promise<RunTaskResponse> {
    return request(`/api/tasks/${encodeURIComponent(taskId)}/run`, {
      method: "POST",
      body: {},
    });
  },

  async respondTask(
    taskId: string,
    input: RespondTaskBody,
  ): Promise<RespondTaskResponse> {
    return request(`/api/tasks/${encodeURIComponent(taskId)}/respond`, {
      method: "POST",
      body: input,
    });
  },

  async artifacts(
    companyId: string,
    params: { taskId?: string } = {},
  ): Promise<{ artifacts: ArtifactView[] }> {
    const suffix = params.taskId
      ? `?taskId=${encodeURIComponent(params.taskId)}`
      : "";
    return request(`/api/companies/${companyId}/artifacts${suffix}`);
  },

  /* ------------------------------------------------------------ settings */

  async providers(companyId: string): Promise<ProvidersResponse> {
    return request(`/api/companies/${companyId}/providers`);
  },

  async classificationModelSettings(
    companyId: string,
  ): Promise<ClassificationModelSettingsResponse> {
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/knowledge/classification/settings`,
    );
  },

  async saveClassificationModelSettings(
    companyId: string,
    settings: ClassificationModelSettings,
  ): Promise<ClassificationModelSettingsResponse> {
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/knowledge/classification/settings`,
      {
        method: "PUT",
        body: settings,
      },
    );
  },

  async testClassificationModelSettings(
    companyId: string,
  ): Promise<ClassificationModelSettingsTestResponse> {
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/knowledge/classification/settings/test`,
      {
        method: "POST",
        body: {},
      },
    );
  },

  async createProvider(
    companyId: string,
    input: CreateProviderBody,
  ): Promise<{ provider: ProviderView }> {
    return request(`/api/companies/${companyId}/providers`, {
      method: "POST",
      body: input,
    });
  },

  async updateProvider(
    companyId: string,
    providerId: string,
    patch: UpdateProviderBody,
  ): Promise<unknown> {
    return request(`/api/companies/${companyId}/providers/${providerId}`, {
      method: "PATCH",
      body: patch,
    });
  },

  async deleteProvider(companyId: string, providerId: string): Promise<void> {
    await request(`/api/companies/${companyId}/providers/${providerId}`, {
      method: "DELETE",
    });
  },

  async testProvider(
    companyId: string,
    providerId: string,
    keyId?: string,
  ): Promise<ProviderTestResponse> {
    return request(`/api/companies/${companyId}/providers/${providerId}/test`, {
      method: "POST",
      body: keyId ? { keyId } : {},
    });
  },

  /* -------------------------------------------------------------- API key */

  async providerKeys(
    companyId: string,
    providerId: string,
  ): Promise<{ keys: ProviderKeyView[] }> {
    return request(`/api/companies/${companyId}/providers/${providerId}/keys`);
  },

  async createProviderKey(
    companyId: string,
    providerId: string,
    input: CreateProviderKeyBody,
  ): Promise<{ key: ProviderKeyView }> {
    return request(`/api/companies/${companyId}/providers/${providerId}/keys`, {
      method: "POST",
      body: input,
    });
  },

  async updateProviderKey(
    companyId: string,
    providerId: string,
    keyId: string,
    patch: UpdateProviderKeyBody,
  ): Promise<{ key: ProviderKeyView }> {
    return request(
      `/api/companies/${companyId}/providers/${providerId}/keys/${keyId}`,
      {
        method: "PATCH",
        body: patch,
      },
    );
  },

  async deleteProviderKey(
    companyId: string,
    providerId: string,
    keyId: string,
  ): Promise<void> {
    await request(
      `/api/companies/${companyId}/providers/${providerId}/keys/${keyId}`,
      { method: "DELETE" },
    );
  },

  async testProviderKey(
    companyId: string,
    providerId: string,
    keyId: string,
  ): Promise<ProviderTestResponse> {
    return request(
      `/api/companies/${companyId}/providers/${providerId}/keys/${keyId}/test`,
      {
        method: "POST",
        body: {},
      },
    );
  },

  /* ------------------------------------------------------------ fetch model */

  async fetchProviderModels(
    companyId: string,
    providerId: string,
    keyId?: string,
  ): Promise<FetchModelsResponse> {
    return request(
      `/api/companies/${companyId}/providers/${providerId}/fetch-models`,
      {
        method: "POST",
        body: keyId ? { keyId } : {},
      },
    );
  },

  async importProviderModels(
    companyId: string,
    providerId: string,
    input: ImportModelsBody,
  ): Promise<ImportModelsResponse> {
    return request(
      `/api/companies/${companyId}/providers/${providerId}/import-models`,
      {
        method: "POST",
        body: input,
      },
    );
  },

  async purgeProviderModels(
    companyId: string,
    providerId: string,
  ): Promise<PurgeModelsResponse> {
    return request(
      `/api/companies/${companyId}/providers/${providerId}/purge-models`,
      {
        method: "POST",
        body: {},
      },
    );
  },

  async createModel(
    companyId: string,
    input: CreateModelBody,
  ): Promise<{ model: ModelOptionView }> {
    return request(`/api/companies/${companyId}/models`, {
      method: "POST",
      body: input,
    });
  },

  async updateModelPricing(
    companyId: string,
    modelId: string,
    input: { costInPerMtok: number; costOutPerMtok: number },
  ): Promise<{ model: ModelOptionView }> {
    return request(`/api/companies/${companyId}/models/${modelId}`, {
      method: "PATCH",
      body: input,
    });
  },

  async updateModelVision(
    companyId: string,
    modelId: string,
    supportsVision: boolean,
  ): Promise<{ model: ModelOptionView }> {
    return request(`/api/companies/${companyId}/models/${modelId}`, {
      method: "PATCH",
      body: { supportsVision },
    });
  },

  async deleteModel(companyId: string, modelId: string): Promise<void> {
    await request(`/api/companies/${companyId}/models/${modelId}`, {
      method: "DELETE",
    });
  },

  async upsertRoute(
    companyId: string,
    input: UpsertRouteBody,
  ): Promise<{ route: ModelRouteView }> {
    return request(`/api/companies/${companyId}/routes`, {
      method: "POST",
      body: input,
    });
  },

  async integrations(companyId: string): Promise<IntegrationsResponse> {
    return request(`/api/companies/${companyId}/integrations`);
  },

  async mcpServers(companyId: string): Promise<{ servers: readonly Record<string, unknown>[] }> {
    return request(`/api/companies/${encodeURIComponent(companyId)}/mcp-servers`);
  },
  async createMcpServer(companyId: string, input: Record<string, unknown>): Promise<{ server: Record<string, unknown>; inboundApiKey?: string }> {
    return request(`/api/companies/${encodeURIComponent(companyId)}/mcp-servers`, { method: "POST", body: input });
  },
  async testMcpServer(companyId: string, id: string): Promise<{ ok: boolean; capabilities?: unknown; message?: string }> {
    return request(`/api/companies/${encodeURIComponent(companyId)}/mcp-servers/${encodeURIComponent(id)}/test`, { method: "POST", body: {} });
  },
  async deleteMcpServer(companyId: string, id: string): Promise<void> {
    await request(`/api/companies/${encodeURIComponent(companyId)}/mcp-servers/${encodeURIComponent(id)}`, { method: "DELETE" });
  },

  async mcpTokens(companyId: string): Promise<McpTokensResponse> {
    return request(`/api/companies/${encodeURIComponent(companyId)}/mcp-tokens`);
  },
  async createMcpToken(companyId: string, body: CreateMcpTokenBody): Promise<CreateMcpTokenResponse> {
    return request(`/api/companies/${encodeURIComponent(companyId)}/mcp-tokens`, {
      method: "POST",
      body,
    });
  },
  async revokeMcpToken(companyId: string, tokenId: string): Promise<{ token: McpAccessTokenView }> {
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/mcp-tokens/${encodeURIComponent(tokenId)}/revoke`,
      { method: "POST", body: {} },
    );
  },
  async deleteMcpToken(companyId: string, tokenId: string): Promise<void> {
    await request(
      `/api/companies/${encodeURIComponent(companyId)}/mcp-tokens/${encodeURIComponent(tokenId)}`,
      { method: "DELETE" },
    );
  },
  async mcpSetup(companyId: string): Promise<McpSetupResponse> {
    return request(`/api/companies/${encodeURIComponent(companyId)}/mcp/setup`);
  },
  mcpSkillMdUrl(companyId: string): string {
    return `/api/companies/${encodeURIComponent(companyId)}/mcp/skill.md`;
  },
  mcpSkillZipUrl(companyId: string): string {
    return `/api/companies/${encodeURIComponent(companyId)}/mcp/skill.zip`;
  },
  async probeInboundMcp(
    companyId: string,
    token: string,
  ): Promise<{ ok: boolean; protocolVersion?: string; toolCount?: number; message?: string }> {
    const endpoint = `/mcp/${encodeURIComponent(companyId)}`;
    const headers: Record<string, string> = {
      "Content-Type": "application/json",
      Authorization: `Bearer ${token.trim()}`,
    };
    const initRes = await fetch(endpoint, {
      method: "POST",
      headers,
      body: JSON.stringify({
        jsonrpc: "2.0",
        id: 1,
        method: "initialize",
        params: {
          protocolVersion: "2025-03-26",
          capabilities: {},
          clientInfo: { name: "marketing-agent-settings-probe", version: "1.0.0" },
        },
      }),
    });
    if (!initRes.ok) {
      const errBody = await initRes.json().catch(() => null) as { error?: { message?: string } } | null;
      return { ok: false, message: errBody?.error?.message ?? `HTTP ${initRes.status}` };
    }
    const initJson = await initRes.json() as {
      result?: { protocolVersion?: string };
      error?: { message?: string };
    };
    if (initJson.error) {
      return { ok: false, message: initJson.error.message ?? "MCP initialize failed" };
    }
    const toolsRes = await fetch(endpoint, {
      method: "POST",
      headers,
      body: JSON.stringify({ jsonrpc: "2.0", id: 2, method: "tools/list", params: {} }),
    });
    if (!toolsRes.ok) {
      return { ok: false, message: `HTTP ${toolsRes.status}` };
    }
    const toolsJson = await toolsRes.json() as {
      result?: { tools?: readonly unknown[] };
      error?: { message?: string };
    };
    if (toolsJson.error) {
      return { ok: false, message: toolsJson.error.message ?? "MCP tools/list failed" };
    }
    return {
      ok: true,
      ...(initJson.result?.protocolVersion ? { protocolVersion: initJson.result.protocolVersion } : {}),
      toolCount: toolsJson.result?.tools?.length ?? 0,
    };
  },

  /* ------------------------------------------------ Google Search Console */

  async gscStatus(companyId: string): Promise<GscStatusResponse> {
    return request(`/api/companies/${encodeURIComponent(companyId)}/gsc/status`);
  },
  async gscSaveServiceAccount(
    companyId: string,
    body: { serviceAccountJson: string; name?: string },
  ): Promise<{ connection: GscConnectionSummary; discoveredSites: readonly GscDiscoveredSite[] }> {
    return request(`/api/companies/${encodeURIComponent(companyId)}/gsc/service-account`, {
      method: "POST",
      body,
    });
  },
  async gscDisconnect(companyId: string): Promise<void> {
    await request(`/api/companies/${encodeURIComponent(companyId)}/gsc/connection`, {
      method: "DELETE",
    });
  },
  async gscDiscoverProperties(
    companyId: string,
  ): Promise<{ sites: readonly GscDiscoveredSite[] }> {
    return request(`/api/companies/${encodeURIComponent(companyId)}/gsc/properties/discover`, {
      method: "POST",
      body: {},
    });
  },
  async gscAddProperty(
    companyId: string,
    body: {
      siteUrl: string;
      label?: string;
      permissionLevel?: string;
      wordpressSiteId?: string | null;
      contentWebsite?: string | null;
      isDefault?: boolean;
    },
  ): Promise<{ property: GscPropertyView }> {
    return request(`/api/companies/${encodeURIComponent(companyId)}/gsc/properties`, {
      method: "POST",
      body,
    });
  },
  async gscUpdateProperty(
    companyId: string,
    propertyId: string,
    patch: {
      label?: string;
      wordpressSiteId?: string | null;
      contentWebsite?: string | null;
      isDefault?: boolean;
    },
  ): Promise<{ property: GscPropertyView }> {
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/gsc/properties/${encodeURIComponent(propertyId)}`,
      { method: "PATCH", body: patch },
    );
  },
  async gscDeleteProperty(companyId: string, propertyId: string): Promise<void> {
    await request(
      `/api/companies/${encodeURIComponent(companyId)}/gsc/properties/${encodeURIComponent(propertyId)}`,
      { method: "DELETE" },
    );
  },
  async gscSync(
    companyId: string,
    propertyId: string,
    rangeDays: GscRangeDays = 28,
  ): Promise<{ property: GscPropertyView; snapshot: GscAnalyticsPayload }> {
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/gsc/properties/${encodeURIComponent(propertyId)}/sync`,
      { method: "POST", body: { rangeDays } },
    );
  },
  async gscAnalytics(
    companyId: string,
    propertyId: string,
    rangeDays: GscRangeDays = 28,
  ): Promise<GscAnalyticsResponse> {
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/gsc/properties/${encodeURIComponent(propertyId)}/analytics?rangeDays=${rangeDays}`,
    );
  },
  async gscInspectUrl(
    companyId: string,
    propertyId: string,
    url: string,
  ): Promise<{ inspection: GscUrlInspectionResult }> {
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/gsc/properties/${encodeURIComponent(propertyId)}/inspect-url`,
      { method: "POST", body: { url } },
    );
  },
  async gscExportKb(
    companyId: string,
    propertyId: string,
    rangeDays: GscRangeDays = 28,
  ): Promise<GscExportKbResponse> {
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/gsc/properties/${encodeURIComponent(propertyId)}/export-kb`,
      { method: "POST", body: { rangeDays } },
    );
  },

  async emailInboxStatus(companyId: string): Promise<EmailInboxStatusResponse> {
    return request(`/api/companies/${encodeURIComponent(companyId)}/email-inbox/status`);
  },
  async emailInboxSync(companyId: string): Promise<EmailInboxSyncResponse> {
    return request(`/api/companies/${encodeURIComponent(companyId)}/email-inbox/sync`, {
      method: "POST",
    });
  },
  async emailInboxList(
    companyId: string,
    params?: {
      status?: InboundEmailStatus | "";
      sentiment?: InboundEmailSentiment | "";
      intent?: InboundEmailIntent | "";
      unreadOnly?: boolean;
      hideAutoReply?: boolean;
      q?: string;
      limit?: number;
      offset?: number;
    },
  ): Promise<EmailInboxListResponse> {
    const query = new URLSearchParams();
    if (params?.status) query.set("status", params.status);
    if (params?.sentiment) query.set("sentiment", params.sentiment);
    if (params?.intent) query.set("intent", params.intent);
    if (params?.unreadOnly) query.set("unreadOnly", "true");
    if (params?.hideAutoReply !== undefined) {
      query.set("hideAutoReply", params.hideAutoReply ? "true" : "false");
    }
    if (params?.q?.trim()) query.set("q", params.q.trim());
    if (params?.limit) query.set("limit", String(params.limit));
    if (params?.offset) query.set("offset", String(params.offset));
    const qs = query.toString();
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/email-inbox/messages${qs ? `?${qs}` : ""}`,
    );
  },
  async emailInboxGet(companyId: string, messageId: string): Promise<EmailInboxDetailResponse> {
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/email-inbox/messages/${encodeURIComponent(messageId)}`,
    );
  },
  async emailInboxUpdate(
    companyId: string,
    messageId: string,
    body: { isRead?: boolean; status?: InboundEmailStatus },
  ): Promise<EmailInboxDetailResponse> {
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/email-inbox/messages/${encodeURIComponent(messageId)}`,
      { method: "PATCH", body },
    );
  },
  async emailInboxAnalyze(companyId: string, messageId: string): Promise<EmailInboxAnalyzeResponse> {
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/email-inbox/messages/${encodeURIComponent(messageId)}/analyze`,
      { method: "POST" },
    );
  },
  async emailInboxReply(
    companyId: string,
    messageId: string,
    body: { subject?: string; body: string },
  ): Promise<EmailInboxReplyResponse> {
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/email-inbox/messages/${encodeURIComponent(messageId)}/reply`,
      { method: "POST", body },
    );
  },

  async ideasList(
    companyId: string,
    params?: {
      category?: IdeaCategory | "";
      status?: IdeaStatus | "";
      impact?: IdeaLevel | "";
      q?: string;
      limit?: number;
      offset?: number;
    },
  ): Promise<GrowthIdeasListResponse> {
    const query = new URLSearchParams();
    if (params?.category) query.set("category", params.category);
    if (params?.status) query.set("status", params.status);
    if (params?.impact) query.set("impact", params.impact);
    if (params?.q?.trim()) query.set("q", params.q.trim());
    if (params?.limit) query.set("limit", String(params.limit));
    if (params?.offset) query.set("offset", String(params.offset));
    const qs = query.toString();
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/ideas${qs ? `?${qs}` : ""}`,
    );
  },

  async ideasCreate(
    companyId: string,
    body: CreateIdeaBody,
  ): Promise<{ idea: GrowthIdeaView }> {
    return request(`/api/companies/${encodeURIComponent(companyId)}/ideas`, {
      method: "POST",
      body,
    });
  },

  async ideasUpdate(
    companyId: string,
    ideaId: string,
    body: UpdateIdeaBody,
  ): Promise<{ idea: GrowthIdeaView }> {
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/ideas/${encodeURIComponent(ideaId)}`,
      { method: "PATCH", body },
    );
  },

  async ideasDelete(
    companyId: string,
    ideaId: string,
  ): Promise<{ deleted: boolean; id: string }> {
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/ideas/${encodeURIComponent(ideaId)}`,
      { method: "DELETE" },
    );
  },

  async ideasGenerate(
    companyId: string,
    body: GenerateIdeasBody = {},
  ): Promise<GenerateIdeasResponse> {
    return request(`/api/companies/${encodeURIComponent(companyId)}/ideas/generate`, {
      method: "POST",
      body,
    });
  },

  async wordpressSites(companyId: string): Promise<{ sites: WordpressSiteView[] }> {
    return request(`/api/companies/${encodeURIComponent(companyId)}/wordpress/sites`);
  },
  async createWordpressSite(
    companyId: string,
    body: {
      name: string;
      url: string;
      username: string;
      applicationPassword: string;
      environment?: string;
      browserChannelId?: string | null;
      seoPlugin?: string | null;
    },
  ): Promise<{ site: WordpressSiteView }> {
    return request(`/api/companies/${encodeURIComponent(companyId)}/wordpress/sites`, {
      method: "POST",
      body,
    });
  },
  async updateWordpressSite(
    companyId: string,
    siteId: string,
    body: {
      name?: string;
      username?: string;
      applicationPassword?: string;
      browserChannelId?: string | null;
      seoPlugin?: string | null;
      environment?: string;
    },
  ): Promise<{ site: WordpressSiteView }> {
    return request(`/api/companies/${encodeURIComponent(companyId)}/wordpress/sites/${encodeURIComponent(siteId)}`, {
      method: "PATCH",
      body,
    });
  },
  async deleteWordpressSite(companyId: string, siteId: string): Promise<void> {
    await request(`/api/companies/${encodeURIComponent(companyId)}/wordpress/sites/${encodeURIComponent(siteId)}`, {
      method: "DELETE",
    });
  },
  async testWordpressSite(
    companyId: string,
    siteId: string,
  ): Promise<{ ok: boolean; site?: WordpressSiteView; capabilities?: Record<string, unknown> }> {
    return request(`/api/companies/${encodeURIComponent(companyId)}/wordpress/sites/${encodeURIComponent(siteId)}/test`, {
      method: "POST",
      body: {},
    });
  },
  async wordpressResources(
    companyId: string,
    siteId: string,
    resource: string,
    search?: string,
  ): Promise<{ items: WordpressResourceItem[] }> {
    const query = new URLSearchParams({ resource });
    if (search && search.trim().length > 0) query.set("search", search.trim());
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/wordpress/sites/${encodeURIComponent(siteId)}/resources?${query.toString()}`,
    );
  },
  async wordpressJobs(companyId: string): Promise<{ jobs: WordpressJobView[] }> {
    return request(`/api/companies/${encodeURIComponent(companyId)}/wordpress/jobs`);
  },
  async createWordpressJob(
    companyId: string,
    body: {
      siteId: string;
      action: WordpressJobInput['action'];
      resource: WordpressJobInput['resource'];
      resourceId?: string | number;
      data: Record<string, unknown>;
      sourceJobId?: string;
      urls?: string[];
      idempotencyKey?: string;
    },
  ): Promise<{ job: WordpressJobView }> {
    return request(`/api/companies/${encodeURIComponent(companyId)}/wordpress/jobs`, {
      method: "POST",
      body,
    });
  },
  async approveWordpressJob(companyId: string, jobId: string, hash: string): Promise<void> {
    await request(`/api/companies/${encodeURIComponent(companyId)}/wordpress/jobs/${encodeURIComponent(jobId)}/approve`, {
      method: "POST",
      body: { hash },
    });
  },
  async cancelWordpressJob(companyId: string, jobId: string): Promise<void> {
    await request(`/api/companies/${encodeURIComponent(companyId)}/wordpress/jobs/${encodeURIComponent(jobId)}/cancel`, {
      method: "POST",
      body: {},
    });
  },

  async upsertIntegration(
    companyId: string,
    input: UpsertIntegrationBody,
  ): Promise<{ integration: IntegrationView }> {
    return request(`/api/companies/${companyId}/integrations`, {
      method: "POST",
      body: input,
    });
  },

  async testIntegration(
    companyId: string,
    integrationId: string,
  ): Promise<IntegrationTestResponse> {
    return request(
      `/api/companies/${companyId}/integrations/${integrationId}/test`,
      {
        method: "POST",
        body: {},
      },
    );
  },

  /** OAuth entry point. The API may return a URL or redirect directly; callers use
   * this method when an application wants to open the provider in the same tab. */
  oauthStartUrl(companyId: string, provider: string): string {
    return `/oauth/${encodeURIComponent(provider)}/start?companyId=${encodeURIComponent(companyId)}`;
  },

  async saveOAuthApp(companyId: string, provider: string, input: { clientId: string; clientSecret: string; name?: string }): Promise<void> {
    await request(`/api/companies/${encodeURIComponent(companyId)}/oauth/${encodeURIComponent(provider)}/app`, { method: "PATCH", body: input });
  },

  async oauthApp(companyId: string, provider: string): Promise<{ configured: boolean; name: string | null }> {
    return request(`/api/companies/${encodeURIComponent(companyId)}/oauth/${encodeURIComponent(provider)}/app`);
  },

  async integrationOptions(
    companyId: string,
    kind: string,
  ): Promise<{
    options: readonly { id: string; name: string; type?: string }[];
  }> {
    const result = await request<{ options: readonly unknown[] }>(
      `/api/companies/${encodeURIComponent(companyId)}/integrations/${encodeURIComponent(kind)}/options`,
    );
    return {
      options: result.options.map((value, index) => {
        if (typeof value === "string") return { id: value, name: value };
        const item = value as Record<string, unknown>;
        const id = String(item.id ?? item.resourceName ?? item.siteUrl ?? item.urn ?? index);
        const name = String(item.name ?? item.displayName ?? item.siteUrl ?? item.resourceName ?? id);
        return { id, name, ...(typeof item.type === "string" ? { type: item.type } : {}) };
      }),
    };
  },

  async updateIntegrationDefaults(
    companyId: string,
    integrationId: string,
    defaults: Record<string, unknown>,
  ): Promise<{ integration: IntegrationView }> {
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/integrations/${encodeURIComponent(integrationId)}/defaults`,
      { method: "PATCH", body: defaults },
    );
  },

  async reconnectIntegration(
    companyId: string,
    integrationId: string,
  ): Promise<{ url?: string }> {
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/integrations/${encodeURIComponent(integrationId)}/reconnect`,
      { method: "POST", body: {} },
    );
  },

  async deleteIntegration(
    companyId: string,
    integrationId: string,
  ): Promise<void> {
    await request(
      `/api/companies/${encodeURIComponent(companyId)}/integrations/${encodeURIComponent(integrationId)}`,
      { method: "DELETE" },
    );
  },

  /** Active tier routes mapping capability tiers to primary and fallback models. */
  async routes(companyId: string): Promise<{ routes: ModelRouteView[] }> {
    return request(`/api/companies/${companyId}/routes`);
  },

  async limits(companyId: string): Promise<LimitsView> {
    return request(`/api/companies/${companyId}/limits`);
  },

  async updateLimits(companyId: string, patch: unknown): Promise<LimitsView> {
    return request(`/api/companies/${companyId}/limits`, {
      method: "PATCH",
      body: patch,
    });
  },

  /* --------------------------------------------------------------- costs */

  async costs(
    companyId: string,
    range: { from?: string; to?: string } = {},
  ): Promise<CostsResponse> {
    const search = new URLSearchParams();
    if (range.from) search.set("from", range.from);
    if (range.to) search.set("to", range.to);
    const suffix = search.toString().length > 0 ? `?${search.toString()}` : "";
    return request(`/api/companies/${companyId}/costs${suffix}`);
  },

  async runs(companyId: string): Promise<{ runs: RunView[] }> {
    return request(`/api/companies/${companyId}/runs`);
  },

  async audit(companyId: string): Promise<unknown> {
    return request(`/api/companies/${companyId}/audit`);
  },

  /* ------------------------------------------------------------- diagram */

  async diagram(companyId: string): Promise<DiagramResponse> {
    return request(`/api/companies/${companyId}/diagram`);
  },

  /* -------------------------------------------------------- 3D AI office */

  async officeOverview(companyId: string): Promise<OfficeOverviewResponse> {
    return request(`/api/companies/${companyId}/office/overview`);
  },

  async officeDesk(companyId: string, role: string): Promise<OfficeAgentDeskResponse> {
    return request(`/api/companies/${companyId}/office/desks/${role}`);
  },

  async officeTasks(
    companyId: string,
    params: { role?: string; status?: string } = {},
  ): Promise<OfficeTasksResponse> {
    const search = new URLSearchParams();
    if (params.role) search.set("role", params.role);
    if (params.status) search.set("status", params.status);
    const suffix = search.toString() ? `?${search.toString()}` : "";
    return request(`/api/companies/${companyId}/office/tasks${suffix}`);
  },

  async officeDispatch(
    companyId: string,
    input: OfficeDispatchTaskInput,
  ): Promise<OfficeDispatchTaskResponse> {
    return request(`/api/companies/${companyId}/office/dispatch`, {
      method: "POST",
      body: input,
    });
  },

  async officePing(
    companyId: string,
    role: string,
    message?: string,
  ): Promise<OfficeDeskPingResponse> {
    return request(`/api/companies/${companyId}/office/desks/${role}/ping`, {
      method: "POST",
      body: { message },
    });
  },

  /* ------------------------------------------- content sheet proposals */

  async contentProposals(
    companyId: string,
    params: {
      sourceId?: string;
      conversationId?: string;
      status?: string;
      limit?: number;
    } = {},
  ): Promise<SheetProposalsListResponse> {
    const search = new URLSearchParams();
    if (params.sourceId) search.set("sourceId", params.sourceId);
    if (params.conversationId) search.set("conversationId", params.conversationId);
    if (params.status) search.set("status", params.status);
    if (params.limit) search.set("limit", String(params.limit));
    const suffix = search.toString() ? `?${search.toString()}` : "";
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/content-proposals${suffix}`,
    );
  },

  async approveContentProposal(
    companyId: string,
    proposalId: string,
    options?: { force?: boolean },
  ): Promise<SheetProposalMutationResponse> {
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/content-proposals/${encodeURIComponent(proposalId)}/approve`,
      {
        method: "POST",
        body: { force: Boolean(options?.force) },
      },
    );
  },

  async rejectContentProposal(
    companyId: string,
    proposalId: string,
    note?: string,
  ): Promise<SheetProposalMutationResponse> {
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/content-proposals/${encodeURIComponent(proposalId)}/reject`,
      {
        method: "POST",
        body: note ? { note } : {},
      },
    );
  },

  async rollbackContentProposal(
    companyId: string,
    proposalId: string,
  ): Promise<SheetProposalMutationResponse> {
    return request(
      `/api/companies/${encodeURIComponent(companyId)}/content-proposals/${encodeURIComponent(proposalId)}/rollback`,
      {
        method: "POST",
        body: {},
      },
    );
  },
};


/**
 * Parsed SSE event. `type` matches `StreamEventType`; `data` carries event payload.
 */
export interface StreamEvent {
  readonly type: string;
  readonly data: unknown;
  readonly at: number;
  /** Scope from the server envelope, when present. */
  readonly companyId?: string;
}

/**
 * Open an EventSource stream for a conversation.
 * EventSource sends same-origin cookies and reconnects automatically; callers
 * should reload snapshot state on reconnect. Returns a disposer that closes the stream.
 */
export function openConversationStream(
  conversationId: string,
  handlers: {
    onEvent: (event: StreamEvent) => void;
    onError?: (error: Event) => void;
    onOpen?: () => void;
  },
): () => void {
  const source = new EventSource(`/api/conversations/${conversationId}/stream`);
  const forward = (type: string) => (message: MessageEvent<string>) => {
    let data: unknown = message.data;
    try {
      data = JSON.parse(message.data) as unknown;
    } catch {
      // Keep legacy data available to chat; workflow only uses validated metadata.
    }
    if (
      data !== null &&
      typeof data === "object" &&
      "payload" in data &&
      "type" in data
    ) {
      const envelope = data as {
        type: unknown;
        payload: unknown;
        companyId?: unknown;
        at?: unknown;
      };
      const serverAt =
        typeof envelope.at === "string" ? Date.parse(envelope.at) : NaN;
      handlers.onEvent({
        type: typeof envelope.type === "string" ? envelope.type : type,
        data: envelope.payload,
        at: Number.isFinite(serverAt) ? serverAt : Date.now(),
        ...(typeof envelope.companyId === "string"
          ? { companyId: envelope.companyId }
          : {}),
      });
    } else {
      handlers.onEvent({ type, data, at: Date.now() });
    }
  };

  // Subscribe to all known event types plus default `message` for forward compatibility.
  for (const type of [
    "leader.thinking",
    "leader.replied",
    "brief.updated",
    "plan.created",
    "task.updated",
    "agent.started",
    "tool.called",
    "artifact.created",
    "agent.message",
    "review.completed",
    "report.created",
    "execution.completed",
    "execution.failed",
    "warning",
    "conversation.updated",
    "run.started",
    "run.finished",
    "model.started",
    "model.finished",
    "run.retrying",
    "tool.started",
    "tool.finished",
    "sheet_proposal.updated",
    "message",
  ]) {
    source.addEventListener(type, forward(type) as EventListener);
  }

  source.onopen = () => handlers.onOpen?.();
  source.onerror = (error) => handlers.onError?.(error);

  return () => source.close();
}
