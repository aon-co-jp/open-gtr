# aruaru-llm からの移植状況(2026-12-31)

aruaru-llm の Connect 機能 84 個のうち、open-gtr にあるのは 13 個、残りは 71 個。
**残りがある間は aruaru-llm を削除・停止しない。** 移植済みでも中身は簡易版の場合があり、削除前に動作を比べる。

## 移植済み
Chat, ChatProvidersCompletePriority, Classify, GenerateQwen, KnowledgeSearch, MediaSearch, Ocr, QwenInstall, QwenSelect, Rerank, Runtime, SearchRaw, Translate

## 未移植
Accelerators, AdmissionStats, BackgroundFoldStatus, BackgroundFoldTask, BackgroundFoldTaskResult, ChatProvidersActive, ChatProvidersComplete, ChatProvidersCompleteMulti, ClassifyPii, ClassifySecurity, ClearChatProviderSettings, ClearGithubSearchSettings, ClearGoogleSearchSettings, ClearYoutubeSearchSettings, DeepseekSelect, DeepseekStatus, DownloadLarger, DownloadSmaller, Generate, GenerateDeepseek, GenerateSpeculative, GenerateWithSearch, GeoFuji, GeoLookup, GeoRandom, GeoTours, GetChatProviderSettings, GetGithubSearchSettings, GetGoogleSearchSettings, GetProviderPrioritySettings, GetYoutubeSearchSettings, KnowledgeAdd, ListTenants, ModelsCatalog, ModelsCompatible, ModelsFoldLayers, ModelsInstall, ModelsLayerRedundancy, ModelsOptimizeCache, ModelsSelect, NewsAiLatest, NewsAiRefresh, NewsFor, NewsLatest, NewsPruneArchive, NewsRefresh, OcrCharset, OcrCorrect, OcrFill, OcrFont, OcrGlyphRank, OcrLanguages, OcrPrepare, OcrPropose, OcrScan, PersonaPrompt, QwenCatalog, Recommend, RecommendAndDownload, ReferralsCheck, RegisterTenant, RemoveTenant, ResetProviderPrioritySettings, SearchFallbackStatus, SecurityClassifyTraffic, SetChatProviderSettings, SetGithubSearchSettings, SetGoogleSearchSettings, SetProviderPrioritySettings, SetYoutubeSearchSettings, Transcribe
