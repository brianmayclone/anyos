/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
typedef unsigned sysdir_search_path_enumeration_state, sysdir_search_path_directory_t, sysdir_search_path_domain_mask_t;
__BEGIN_DECLS
sysdir_search_path_enumeration_state sysdir_start_search_path_enumeration(sysdir_search_path_directory_t, sysdir_search_path_domain_mask_t); sysdir_search_path_enumeration_state sysdir_get_next_search_path_enumeration(sysdir_search_path_enumeration_state, char *);
__END_DECLS
