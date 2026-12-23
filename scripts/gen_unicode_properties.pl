#!/usr/bin/env perl
# Copyright (c) 2024-2026 Christian Moeller
# SPDX-License-Identifier: MIT
#
# Writes the property part of libs/libjs/src/regexp/tables.rs from the Unicode
# Character Database shipped with Perl: every script, and the binary
# properties of ECMA-262 (table "Binary Unicode property aliases").
#
#   perl scripts/gen_unicode_properties.pl libs/libjs/src/regexp/tables.rs
use strict;
use warnings;
use Unicode::UCD qw(prop_invlist prop_values prop_value_aliases prop_aliases);

my @binary = qw(
    ASCII ASCII_Hex_Digit Alphabetic Bidi_Control Bidi_Mirrored Case_Ignorable
    Cased Changes_When_Casefolded Changes_When_Casemapped
    Changes_When_Lowercased Changes_When_NFKC_Casefolded
    Changes_When_Titlecased Changes_When_Uppercased Dash
    Default_Ignorable_Code_Point Deprecated Diacritic Emoji Emoji_Component
    Emoji_Modifier Emoji_Modifier_Base Emoji_Presentation
    Extended_Pictographic Extender Grapheme_Base Grapheme_Extend Hex_Digit
    IDS_Binary_Operator IDS_Trinary_Operator ID_Continue ID_Start Ideographic
    Join_Control Logical_Order_Exception Lowercase Math
    Noncharacter_Code_Point Pattern_Syntax Pattern_White_Space Quotation_Mark
    Radical Regional_Indicator Sentence_Terminal Soft_Dotted
    Terminal_Punctuation Unified_Ideograph Uppercase Variation_Selector
    White_Space XID_Continue XID_Start);
# Short names of the standard that Perl spells differently or lacks.
my %short = (ASCII => '', Emoji => '', Emoji_Component => 'EComp', Emoji_Modifier => 'EMod',
    Emoji_Modifier_Base => 'EBase', Emoji_Presentation => 'EPres',
    Extended_Pictographic => 'ExtPict', Regional_Indicator => 'RI', White_Space => 'space');

my ($path) = @ARGV or die "usage: $0 tables.rs\n";
my (@properties, @ranges);
sub add {
    my ($name, $short, @list) = @_;
    die "no data for $name" unless @list;
    push @list, 0x110000 if @list % 2;
    push @ranges, @list;
    push @properties, sprintf('    ("%s", "%s", %d),', $name, $short, scalar @ranges);
}
for my $prefix ('Script', 'Script_Extensions') {
    for my $value (sort(prop_values('Script'))) {
        my ($short, $long) = prop_value_aliases('Script', $value);
        next unless $long;
        next if $long eq 'Unknown' || $long eq 'Katakana_Or_Hiragana';
        add("$prefix=$long", $short, prop_invlist("$prefix=$long"));
    }
}
for my $name (@binary) {
    my $short = $short{$name} // (prop_aliases($name))[0];
    add($name, $short eq $name ? '' : $short, prop_invlist($name));
}
die 'the offsets need u16' if @ranges > 0xffff;

open(my $in, '<', $path) or die $!;
my $text = do { local $/; <$in> };
close $in;
$text =~ s{/// Properties held as ranges.*}{}s or die 'marker missing';
$text .= "/// Properties held as ranges: name, short name, and the end in `RANGES`.\n";
$text .= sprintf("pub(super) static PROPERTIES: [(&str, &str, u16); %d] = [\n", scalar @properties);
$text .= join("\n", @properties) . "\n];\n\n";
$text .= "/// Alternating first and past-the-end code points.\n";
$text .= sprintf("pub(super) static RANGES: [u32; %d] = [\n", scalar @ranges);
while (my @line = splice(@ranges, 0, 12)) {
    $text .= '    ' . join(', ', map { sprintf '0x%x', $_ } @line) . ",\n";
}
$text .= "];\n";
open(my $out, '>', $path) or die $!;
print $out $text;
close $out;
