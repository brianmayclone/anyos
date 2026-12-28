# Planned tasks: a new list replaces the earlier one, applies at once and passes on all arguments.
rm -f /pt-old /pt-one /pt-two
echo "0 0 1 1 * /System/bin/true
* * * * * /System/bin/touch /pt-old" > /pt-list
crontab /pt-list
echo "* * * * * /System/bin/touch /pt-one /pt-two" > /pt-list
crontab /pt-list
crontab -l > /pt-shown
sleep 70
crontab -r
crontab -l >> /pt-shown
cat /pt-shown
grep pt-old /pt-shown && touch /pt-old
ls /pt-one /pt-two && test ! -e /pt-old && grep "no crontab" /pt-shown && echo "planned_tasks: PASS"
rm -f /pt-list /pt-shown /pt-old /pt-one /pt-two
