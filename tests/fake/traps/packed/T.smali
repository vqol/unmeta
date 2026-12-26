.class public LT;
.super Ljava/lang/Object;

.method public static show(I)Ljava/lang/String;
    .locals 3
    invoke-static {p0}, Ljava/lang/Integer;->toString(I)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static test(I)V
    .locals 4
    const/16 v0, 0x141
    packed-switch p0, :data
    :change
    const/16 v0, 0x242
    :join
    invoke-static {v0}, LT;->show(I)Ljava/lang/String;
    return-void
    :data
    .packed-switch -0x1
        :join
        :change
    .end packed-switch
.end method
