//! Knowledge base chunking, embeddings, hybrid FTS5 + vector RRF retrieval,
//! file text extraction, disk indexing, and background classification.

pub mod chunker;
pub mod classifier;
pub mod embeddings;
pub mod extract;
pub mod frontmatter;
pub mod indexer;
pub mod retriever;

pub use chunker::{chunk_markdown, heading_anchor_url};
pub use classifier::{spawn_classification_worker, KnowledgeClassifierSettings};
pub use embeddings::{hash_embed, EmbeddingProvider};
pub use extract::{extract_docx_text, extract_uploaded_file, ExtractedUpload};
pub use frontmatter::{infer_category_from_path, parse_frontmatter, ParsedFrontmatter};
pub use indexer::{embed_chunks, index_company_directory, IndexSummary};
pub use retriever::hybrid_retrieve;
