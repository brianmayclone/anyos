# The base has directories that differ only in letter case, such as Sys and sys.
use Sys::Hostname;
use Pod::Usage;
my $dir = '/usr/lib/x86_64-linux-gnu/perl/5.36';
opendir(my $d, $dir) or die "$dir: $!";
my $names = join ' ', sort grep { /^sys$/i } readdir $d;
die "directories: $names\n" if $names ne 'Sys sys';
die "sys/ioctl.ph: $!\n" if !-s "$dir/sys/ioctl.ph";

# Files that programs make themselves. A new spelling is a rename.
my $work = "/var/lib/case-$$"; # /tmp may be in memory, which does not fold
mkdir $work and chdir $work or die "$work: $!";
die "found too early\n" if -e 'ab';
mkdir 'Ab' or die "Ab: $!";
die "ab is Ab\n" if -e 'ab';
open(my $f, '>', 'Ab/x') or die "Ab/x: $!"; close $f;
die "into itself\n" if rename('Ab', 'ab/Ab') || !-e 'Ab/x';
open($f, '>', 'Text') or die "$!"; print $f "text"; close $f;
system('cp Text text && echo more >> text') == 0 && -s 'Text' == 4 && -s 'text' == 9 or die "cp beside it\n";
unlink('Text', 'text') == 2 or die "unlink\n";
system('mv', 'Ab', 'ab') == 0 or die "mv\n";
opendir($d, '.') or die "$!";
$names = join ' ', grep { !/^\.\.?$/ } readdir $d;
die "after mv: $names\n" if $names ne 'ab' || !-e 'ab/x';
system('rm', '-r', 'ab') == 0 or die "rm\n";
chdir '/'; rmdir $work or die "$work: $!";
print "linux_case_names.pl: PASS\n";
