/* SPDX-License-Identifier: MIT */
/* Messages between a program that shows web pages and the service that draws
 * them, version 1. The same numbers as in src/messages.rs; a test compares them.
 *
 * Every message begins with 16 bytes, the smallest byte first: length of the
 * content (4), kind (2), flags (2), view (4), task (4). Numbers in the content
 * have four bytes, yes and no are 1 and 0, texts are a length and UTF-8 without
 * a zero at the end, lists are a count and the entries.
 *
 * After WEBWIRE_REPORT_MEMORY one zero byte follows that belongs to no message.
 * The descriptor of the memory comes with it. */
#ifndef WEBWIRE_H
#define WEBWIRE_H

#define WEBWIRE_VERSION 1
#define WEBWIRE_HEADER 16
#define WEBWIRE_LONGEST 1048576u
#define WEBWIRE_ANSWER 1

/* From the program to the service */
#define WEBWIRE_REQUEST_HELLO 1
#define WEBWIRE_REQUEST_OPEN 2
#define WEBWIRE_REQUEST_CLOSE 3
#define WEBWIRE_REQUEST_LOAD_TEXT 4
#define WEBWIRE_REQUEST_RESIZE 5
#define WEBWIRE_REQUEST_POINTER 6
#define WEBWIRE_REQUEST_SCROLL 7
#define WEBWIRE_REQUEST_RUN_SCRIPT 8
#define WEBWIRE_REQUEST_PICTURE_READ 9
#define WEBWIRE_REQUEST_LOAD_STATIC 10
#define WEBWIRE_REQUEST_WATCH_NAVIGATION 11

/* From the service to the program */
#define WEBWIRE_REPORT_WELCOME 1
#define WEBWIRE_REPORT_STATE 2
#define WEBWIRE_REPORT_MEMORY 3
#define WEBWIRE_REPORT_PICTURE 4
#define WEBWIRE_REPORT_SCRIPT_RESULT 5
#define WEBWIRE_REPORT_UNSUPPORTED 6
#define WEBWIRE_REPORT_NAVIGATION 7

#endif
