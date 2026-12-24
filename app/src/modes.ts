/**
 * What may still be asked of the app while viewing. Anything not listed is
 * refused, so a command added later cannot change a document by oversight.
 */
const READING = new Set([
  "state", "new_tab", "activate", "open", "save", "save_all", "close", "export_document", "print_document", "save_clean_copy", "new_from_template",
  "render", "report_refresh", "fragment", "fonts", "symbol_list", "styles", "find_text", "copy_cells", "page_setup",
  "format_state", "paragraph_state", "component_state", "table_state", "inline_state",
  "data_info", "missing_packages", "download_packages", "template_list", "template_settings", "code_items",
  "references", "sources_info", "tracking_info", "comments_list", "proof", "word_counts", "spoken",
]);

export const VIEWING = "Viewing mode: the document cannot be changed. Turn it off on the Review tab.";

export const refused = (command: string, viewing: boolean) => viewing && !READING.has(command);
